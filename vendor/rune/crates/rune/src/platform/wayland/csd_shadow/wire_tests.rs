use std::collections::HashMap;
use std::io::Read;
use std::os::unix::net::UnixStream;
use std::ptr::NonNull;
use std::sync::{Arc, Mutex};

use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_compositor::WlCompositor;
use wayland_client::protocol::wl_registry::WlRegistry;
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle};
use winit::raw_window_handle::{
    RawDisplayHandle, RawWindowHandle, WaylandDisplayHandle, WaylandWindowHandle,
};

use super::policy::{Facts, ShadowSpec, State};
use super::raster::{MARGIN, strips};
use super::wire::SurfaceShadow;
use crate::platform::wayland::wire_test_support::{host_read_once, push_str, push_u32, send_msg, u32_at};

/// A request a shadow's objects got, by the surface it is for.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Sent {
    Subsurface { surface: u32, parent: u32 },
    Below { surface: u32, sibling: u32 },
    Sync { surface: u32 },
    Position { surface: u32, at: (i32, i32) },
    /// The rectangles of the region.
    Input { surface: u32, rects: usize },
    Destination { surface: u32, size: (i32, i32) },
    Scale { surface: u32, scale: i32 },
    /// The attached buffer's size, None for no buffer.
    Attach { surface: u32, buffer: Option<(i32, i32)> },
    Commit { surface: u32 },
    Gone { surface: u32 },
}

#[derive(Default)]
struct Compositor {
    sent: Vec<Sent>,
    /// Every request there was, whoever it was for.
    requests: usize,
    pools: usize,
    /// Live `wl_buffer`s the client attached and wasn't told are free.
    held: Vec<u32>,
    live: HashMap<u32, &'static str>,
    violations: Vec<String>,
}

type Shared = Arc<Mutex<Compositor>>;

/// Objects whose ids nothing may use after their destructor, and those destructors' opcodes.
const DESTRUCTORS: [(&str, u16); 6] = [
    ("wl_surface", 0),
    ("wl_subsurface", 0),
    ("wl_region", 0),
    ("wl_buffer", 0),
    ("wl_shm_pool", 1),
    ("wp_viewport", 0),
];

fn compositor(mut server: UnixStream, globals: Vec<(&'static str, u32)>) -> (Shared, std::thread::JoinHandle<()>) {
    let shared = Shared::default();
    let out = shared.clone();
    let thread = std::thread::spawn(move || {
        let mut objects = HashMap::<u32, &'static str>::from([(1, "wl_display")]);
        let mut subsurfaces = HashMap::<u32, u32>::new();
        let mut viewports = HashMap::<u32, u32>::new();
        let mut regions = HashMap::<u32, usize>::new();
        let mut buffers = HashMap::<u32, (i32, i32)>::new();
        let mut header = [0u8; 8];
        while server.read_exact(&mut header).is_ok() {
            let (id, word) = (u32_at(&header, 0), u32_at(&header, 4));
            let opcode = (word & 0xffff) as u16;
            let mut body = vec![0u8; (word >> 16) as usize - 8];
            if server.read_exact(&mut body).is_err() {
                break;
            }
            let arg = |n: usize| u32_at(&body, n * 4);
            let int = |n: usize| arg(n) as i32;
            let mut state = out.lock().unwrap();
            let Some(&kind) = objects.get(&id) else {
                state.violations.push(format!("request {opcode} for {id}, which is gone"));
                continue;
            };
            if kind != "wl_display" {
                state.requests += 1;
            }
            let mut make = |id: u32, kind: &'static str, state: &mut Compositor| {
                objects.insert(id, kind);
                if DESTRUCTORS.iter().any(|&(k, _)| k == kind) {
                    state.live.insert(id, kind);
                }
            };
            match (kind, opcode) {
                ("wl_display", 0) => {
                    // The callback is the client's to forget; its id comes round again.
                    send_msg(&mut server, arg(0), 0, &0u32.to_ne_bytes()).ok();
                    send_msg(&mut server, 1, 1, &arg(0).to_ne_bytes()).ok();
                }
                ("wl_display", 1) => {
                    make(arg(0), "wl_registry", &mut state);
                    for (n, (interface, version)) in globals.iter().enumerate() {
                        let mut event = Vec::new();
                        push_u32(&mut event, n as u32 + 1);
                        push_str(&mut event, interface);
                        push_u32(&mut event, *version);
                        send_msg(&mut server, arg(0), 0, &event).ok();
                    }
                }
                ("wl_registry", 0) => make(arg(body.len() / 4 - 1), globals[arg(0) as usize - 1].0, &mut state),
                ("wl_compositor", 0) => make(arg(0), "wl_surface", &mut state),
                ("wl_compositor", 1) => {
                    make(arg(0), "wl_region", &mut state);
                    regions.insert(arg(0), 0);
                }
                ("wl_region", 1) => *regions.get_mut(&id).unwrap() += 1,
                ("wl_subcompositor", 1) => {
                    make(arg(0), "wl_subsurface", &mut state);
                    subsurfaces.insert(arg(0), arg(1));
                    state.sent.push(Sent::Subsurface { surface: arg(1), parent: arg(2) });
                }
                ("wl_subsurface", 1) => state.sent.push(Sent::Position { surface: subsurfaces[&id], at: (int(0), int(1)) }),
                ("wl_subsurface", 3) => state.sent.push(Sent::Below { surface: subsurfaces[&id], sibling: arg(0) }),
                ("wl_subsurface", 4) => state.sent.push(Sent::Sync { surface: subsurfaces[&id] }),
                ("wl_subsurface", 5) => state.violations.push("a desynchronized strip".into()),
                ("wp_viewporter", 1) => {
                    make(arg(0), "wp_viewport", &mut state);
                    viewports.insert(arg(0), arg(1));
                }
                ("wp_viewport", 2) => state.sent.push(Sent::Destination { surface: viewports[&id], size: (int(0), int(1)) }),
                // The descriptor comes beside the bytes, and is dropped with them.
                ("wl_shm", 0) => {
                    make(arg(0), "wl_shm_pool", &mut state);
                    state.pools += 1;
                }
                ("wl_shm_pool", 0) => {
                    make(arg(0), "wl_buffer", &mut state);
                    buffers.insert(arg(0), (int(2), int(3)));
                    if int(4) != int(2) * 4 || arg(5) != 0 {
                        state.violations.push(format!("stride {} and format {}", int(4), arg(5)));
                    }
                }
                ("wl_surface", 1) => {
                    let buffer = buffers.get(&arg(0)).copied();
                    if arg(0) != 0 {
                        state.held.push(arg(0));
                    }
                    state.sent.push(Sent::Attach { surface: id, buffer });
                }
                ("wl_surface", 5) => state.sent.push(Sent::Input { surface: id, rects: regions.get(&arg(0)).copied().unwrap_or(usize::MAX) }),
                ("wl_surface", 6) => state.sent.push(Sent::Commit { surface: id }),
                ("wl_surface", 8) => state.sent.push(Sent::Scale { surface: id, scale: int(0) }),
                _ => {}
            }
            if DESTRUCTORS.contains(&(kind, opcode)) {
                if kind == "wl_surface" {
                    if subsurfaces.iter().any(|(object, surface)| *surface == id && objects.contains_key(object)) {
                        state.violations.push(format!("wl_surface {id} went before its role"));
                    }
                    state.sent.push(Sent::Gone { surface: id });
                }
                objects.remove(&id);
                state.live.remove(&id);
                state.held.retain(|&held| held != id);
                send_msg(&mut server, 1, 1, &id.to_ne_bytes()).ok();
            }
        }
    });
    (shared, thread)
}

/// The client the shadow is a guest of: winit, with one window.
struct Client;

impl Dispatch<WlRegistry, GlobalListContents> for Client {
    fn event(_: &mut Self, _: &WlRegistry, _: <WlRegistry as Proxy>::Event, _: &GlobalListContents, _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<WlCompositor, ()> for Client {
    fn event(_: &mut Self, _: &WlCompositor, _: <WlCompositor as Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<WlSurface, ()> for Client {
    fn event(_: &mut Self, _: &WlSurface, _: <WlSurface as Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

struct Desk {
    host: Connection,
    server: UnixStream,
    window: WlSurface,
    shared: Shared,
    thread: std::thread::JoinHandle<()>,
}

const MUTTER: [(&str, u32); 4] = [("wl_compositor", 6), ("wl_subcompositor", 1), ("wl_shm", 1), ("wp_viewporter", 1)];

impl Desk {
    /// None where the machine has no libwayland to load.
    fn new(globals: &[(&'static str, u32)]) -> Option<Desk> {
        let (client, server) = UnixStream::pair().unwrap();
        let (shared, thread) = compositor(server.try_clone().unwrap(), globals.to_vec());
        let host = Connection::from_socket(client).ok()?;
        let (list, queue) = registry_queue_init::<Client>(&host).unwrap();
        let compositor: WlCompositor = list.bind(&queue.handle(), 1..=6, ()).unwrap();
        let window = compositor.create_surface(&queue.handle(), ());
        host.roundtrip().unwrap();
        Some(Desk { host, server, window, shared, thread })
    }

    fn shadow(&self, forced: Option<bool>) -> SurfaceShadow {
        let display = WaylandDisplayHandle::new(NonNull::new(self.host.display().id().as_ptr().cast()).unwrap());
        let window = WaylandWindowHandle::new(NonNull::new(self.window.id().as_ptr().cast()).unwrap());
        SurfaceShadow::from_raw_handles(RawDisplayHandle::Wayland(display), RawWindowHandle::Wayland(window), forced)
            .expect("a live display")
    }

    /// The window presents: its shadow, then its own commit. Then what the compositor got.
    fn present(&self, shadow: &mut SurfaceShadow, facts: &Facts) -> (bool, Vec<Sent>) {
        let synced = shadow.sync(facts);
        self.window.commit();
        self.host.roundtrip().unwrap();
        (synced, std::mem::take(&mut self.shared.lock().unwrap().sent))
    }

    /// The compositor lets go of every buffer it holds.
    fn release(&mut self) {
        for buffer in std::mem::take(&mut self.shared.lock().unwrap().held) {
            send_msg(&mut self.server, buffer, 0, &[]).unwrap();
        }
        self.host.roundtrip().unwrap();
    }

    fn window(&self) -> u32 {
        self.window.id().protocol_id()
    }

    fn live(&self) -> Vec<&'static str> {
        let mut live: Vec<_> = self.shared.lock().unwrap().live.values().copied().collect();
        live.sort_unstable();
        live
    }

    fn end(self) {
        drop(self.window);
        drop(self.host);
        drop(self.server);
        self.thread.join().unwrap();
        assert_eq!(self.shared.lock().unwrap().violations, Vec::<String>::new());
    }
}

const SPEC: ShadowSpec =
    ShadowSpec { size: (400, 300), scale: 1.25, radius: 12.0, continuous: true, active: true, dark: true };
const FLOATS: Facts =
    Facts { own_frame: true, visible: true, maximized: false, full_screen: false, tiled: false, spec: SPEC };

fn attached(sent: &[Sent]) -> Vec<Option<(i32, i32)>> {
    sent.iter().filter_map(|s| if let Sent::Attach { buffer, .. } = s { Some(*buffer) } else { None }).collect()
}

fn strips_of(sent: &[Sent]) -> Vec<u32> {
    sent.iter().filter_map(|s| if let Sent::Subsurface { surface, .. } = s { Some(*surface) } else { None }).collect()
}

#[test]
fn four_silent_strips_go_below_the_window_with_its_commit() {
    let Some(desk) = Desk::new(&MUTTER) else { return };
    let mut shadow = desk.shadow(None);
    assert_eq!(shadow.state(), State::Unmapped);
    let (synced, sent) = desk.present(&mut shadow, &FLOATS);
    assert!(synced);
    assert_eq!(shadow.state(), State::Mapped(SPEC));

    let window = desk.window();
    let surfaces = strips_of(&sent);
    assert_eq!(surfaces.len(), 4);
    for (surface, strip) in surfaces.iter().copied().zip(strips(SPEC.size)) {
        let own: Vec<Sent> = sent
            .iter()
            .filter(|s| match s {
                Sent::Subsurface { surface: s, .. }
                | Sent::Below { surface: s, .. }
                | Sent::Sync { surface: s }
                | Sent::Position { surface: s, .. }
                | Sent::Input { surface: s, .. }
                | Sent::Destination { surface: s, .. }
                | Sent::Scale { surface: s, .. }
                | Sent::Attach { surface: s, .. }
                | Sent::Commit { surface: s }
                | Sent::Gone { surface: s } => *s == surface,
            })
            .cloned()
            .collect();
        let pixels = (strip.width * 5 / 4, strip.height * 5 / 4);
        assert_eq!(
            own,
            [
                Sent::Subsurface { surface, parent: window },
                Sent::Sync { surface },
                Sent::Below { surface, sibling: window },
                Sent::Input { surface, rects: 0 },
                Sent::Position { surface, at: (strip.x, strip.y) },
                Sent::Destination { surface, size: (strip.width, strip.height) },
                Sent::Attach { surface, buffer: Some(pixels) },
                Sent::Commit { surface },
            ]
        );
        let outside = strip.x + strip.width <= 0 || strip.y + strip.height <= 0 || strip.x >= SPEC.size.0 || strip.y >= SPEC.size.1;
        assert!(outside, "{strip:?}");
    }
    assert_eq!(sent.last(), Some(&Sent::Commit { surface: window }), "the window's own commit is last");
    assert_eq!(desk.shared.lock().unwrap().pools, 1);
    drop(shadow);
    desk.host.roundtrip().unwrap();
    assert_eq!(desk.live(), ["wl_surface"], "only the window's surface is left");
    desk.end();
}

#[test]
fn a_frame_that_changes_nothing_of_the_shadow_sends_nothing() {
    let Some(desk) = Desk::new(&MUTTER) else { return };
    let mut shadow = desk.shadow(None);
    desk.present(&mut shadow, &FLOATS);
    let before = desk.shared.lock().unwrap().requests;
    for _ in 0..100 {
        assert!(shadow.sync(&FLOATS));
        assert!(!shadow.wants_frame(&FLOATS));
    }
    desk.host.roundtrip().unwrap();
    assert_eq!(desk.shared.lock().unwrap().requests, before);
    drop(shadow);
    desk.end();
}

#[test]
fn the_shadow_goes_while_the_window_is_against_something_and_comes_back() {
    let Some(mut desk) = Desk::new(&MUTTER) else { return };
    let mut shadow = desk.shadow(None);
    desk.present(&mut shadow, &FLOATS);
    for held in [
        Facts { maximized: true, ..FLOATS },
        Facts { full_screen: true, ..FLOATS },
        Facts { tiled: true, ..FLOATS },
        Facts { visible: false, ..FLOATS },
    ] {
        let (_, sent) = desk.present(&mut shadow, &held);
        assert_eq!(attached(&sent), [None; 4], "{held:?}");
        assert_eq!(shadow.state(), State::Unmapped);
        let (_, sent) = desk.present(&mut shadow, &held);
        assert_eq!(sent, [Sent::Commit { surface: desk.window() }], "once");
        desk.release();
        let (_, sent) = desk.present(&mut shadow, &FLOATS);
        assert!(attached(&sent).iter().all(Option::is_some) && attached(&sent).len() == 4);
        assert!(strips_of(&sent).is_empty(), "the same strips");
        assert_eq!(shadow.state(), State::Mapped(SPEC));
    }
    drop(shadow);
    desk.end();
}

#[test]
fn a_focus_change_repaints_into_a_released_image_and_a_resize_moves_two_sides() {
    let Some(mut desk) = Desk::new(&MUTTER) else { return };
    let mut shadow = desk.shadow(None);
    desk.present(&mut shadow, &FLOATS);
    let blurred = Facts { spec: ShadowSpec { active: false, ..SPEC }, ..FLOATS };
    assert!(shadow.wants_frame(&blurred));
    assert!(!shadow.wants_frame(&blurred), "one frame is asked for, not one a turn");
    let (_, sent) = desk.present(&mut shadow, &blurred);
    assert_eq!(attached(&sent).len(), 4);
    assert!(!sent.iter().any(|s| matches!(s, Sent::Position { .. } | Sent::Destination { .. })), "nothing moved");
    assert_eq!(desk.shared.lock().unwrap().pools, 2, "the first image is on screen");
    for n in 0..6 {
        desk.release();
        desk.present(&mut shadow, if n % 2 == 0 { &FLOATS } else { &blurred });
    }
    assert_eq!(desk.shared.lock().unwrap().pools, 2, "two images take turns");

    desk.release();
    let wider = Facts { spec: ShadowSpec { size: (500, 300), ..SPEC }, ..FLOATS };
    let (_, sent) = desk.present(&mut shadow, &wider);
    let moved: Vec<_> = sent.iter().filter_map(|s| if let Sent::Position { at, .. } = s { Some(*at) } else { None }).collect();
    assert_eq!(moved, [(-MARGIN, -MARGIN), (-MARGIN, 300), (500, 0)], "the left side stays");
    let live = desk.live();
    assert_eq!(live.iter().filter(|kind| **kind == "wl_shm_pool").count(), 1, "images of the old size are gone");
    drop(shadow);
    desk.end();
}

#[test]
fn a_compositor_that_keeps_every_image_is_owed_the_next() {
    let Some(mut desk) = Desk::new(&MUTTER) else { return };
    let mut shadow = desk.shadow(None);
    let of = |width: i32| Facts { spec: ShadowSpec { size: (width, 300), ..SPEC }, ..FLOATS };
    for width in 400..404 {
        assert!(desk.present(&mut shadow, &of(width)).0);
    }
    // Each frame that comes while it does is followed by another being asked for, once.
    for _ in 0..3 {
        assert!(shadow.pending(&of(404)));
        assert!(shadow.wants_frame(&of(404)));
        assert!(!shadow.wants_frame(&of(404)));
        let (synced, sent) = desk.present(&mut shadow, &of(404));
        assert!(!synced);
        assert_eq!(sent, [Sent::Commit { surface: desk.window() }]);
        assert_eq!(shadow.state(), State::Mapped(of(403).spec), "what is on screen");
    }
    desk.release();
    assert!(shadow.wants_frame(&of(404)));
    assert!(desk.present(&mut shadow, &of(404)).0);
    assert_eq!(shadow.state(), State::Mapped(of(404).spec));
    assert!(!shadow.pending(&of(404)) && !shadow.wants_frame(&of(404)), "nothing is owed any more");
    drop(shadow);
    desk.end();
}

#[test]
fn a_compositor_that_draws_decorations_keeps_its_own_shadow() {
    let mut kwin = MUTTER.to_vec();
    kwin.push(("zxdg_decoration_manager_v1", 1));
    let Some(desk) = Desk::new(&kwin) else { return };
    let mut shadow = desk.shadow(None);
    assert_eq!(shadow.state(), State::Unsupported);
    assert!(!shadow.wants_frame(&FLOATS));
    let (_, sent) = desk.present(&mut shadow, &FLOATS);
    assert_eq!(sent, [Sent::Commit { surface: desk.window() }]);
    drop(shadow);

    let mut forced = desk.shadow(Some(true));
    let (_, sent) = desk.present(&mut forced, &FLOATS);
    assert_eq!(attached(&sent).len(), 4);
    drop(forced);
    desk.end();

    let Some(desk) = Desk::new(&MUTTER) else { return };
    assert_eq!(desk.shadow(Some(false)).state(), State::Unsupported);
    desk.end();
}

#[test]
fn without_viewports_strips_are_whole_pixels_of_the_next_scale() {
    let Some(desk) = Desk::new(&MUTTER[..3]) else { return };
    let mut shadow = desk.shadow(None);
    let (_, sent) = desk.present(&mut shadow, &FLOATS);
    let doubled: Vec<_> = strips(SPEC.size).iter().map(|s| Some((s.width * 2, s.height * 2))).collect();
    assert_eq!(attached(&sent), doubled);
    assert_eq!(sent.iter().filter(|s| matches!(s, Sent::Scale { scale: 2, .. })).count(), 4);
    drop(shadow);
    desk.end();
}

#[test]
fn a_compositor_without_subsurfaces_or_shm_is_left_alone_for_good() {
    for missing in ["wl_subcompositor", "wl_shm"] {
        let globals: Vec<_> = MUTTER.into_iter().filter(|(name, _)| *name != missing).collect();
        let Some(desk) = Desk::new(&globals) else { return };
        let mut shadow = desk.shadow(None);
        assert!(desk.present(&mut shadow, &FLOATS).0, "nothing is owed");
        assert_eq!(shadow.state(), State::Unsupported, "{missing}");
        assert_eq!(desk.live(), ["wl_surface"], "what was made of it is gone again");
        let (_, sent) = desk.present(&mut shadow, &FLOATS);
        assert_eq!(sent, [Sent::Commit { surface: desk.window() }]);
        drop(shadow);
        desk.end();
    }
}

#[test]
fn a_strip_that_cannot_be_finished_is_given_back_in_order() {
    let Some(desk) = Desk::new(&MUTTER) else { return };
    let shadow = desk.shadow(None);
    assert!(shadow.try_side(|g, surface, parent| g.attach_subsurface(surface, parent), |g| g.create_region()));
    assert!(!shadow.try_side(|_, _, _| None, |_| panic!("no region for a strip with no place")));
    assert!(!shadow.try_side(|g, surface, parent| g.attach_subsurface(surface, parent), |_| None));
    desk.host.roundtrip().unwrap();
    assert_eq!(desk.live(), ["wl_surface"], "only the window's");
    drop(shadow);
    // Which also says that no surface went before its role.
    desk.end();
}

#[test]
fn a_display_that_dies_under_a_strip_is_sent_no_destroys() {
    use crate::platform::layer_shell::SharedGlobals;
    for made in ["surface", "subsurface"] {
        let Some(desk) = Desk::new(&MUTTER) else { return };
        let shadow = desk.shadow(None);
        let display = desk.host.display().id().as_ptr() as usize;
        assert!(!shadow.try_side(
            |globals, surface, parent| {
                if made == "surface" {
                    SharedGlobals::mark_display_dead(display);
                }
                globals.attach_subsurface(surface, parent)
            },
            |globals| {
                SharedGlobals::mark_display_dead(display);
                globals.create_region()
            },
        ));
        drop(shadow);
        desk.host.roundtrip().unwrap();
        let left: &[&str] = if made == "surface" { &["wl_surface"; 2] } else { &["wl_subsurface", "wl_surface", "wl_surface"] };
        assert_eq!(desk.live(), left, "dead with the {made} made");
        assert!(!desk.shared.lock().unwrap().sent.iter().any(|s| matches!(s, Sent::Gone { .. })));
        desk.end();
    }
}

#[test]
fn a_window_too_large_to_paint_is_sent_nothing() {
    for globals in [&MUTTER[..], &MUTTER[..3]] {
        for spec in [
            ShadowSpec { size: (i32::MAX, i32::MAX), ..SPEC },
            ShadowSpec { scale: 1.0e9, ..SPEC },
        ] {
            let Some(desk) = Desk::new(globals) else { return };
            let mut shadow = desk.shadow(None);
            let (synced, sent) = desk.present(&mut shadow, &Facts { spec, ..FLOATS });
            assert!(synced, "nothing is owed");
            assert_eq!(attached(&sent), []);
            assert_eq!(desk.shared.lock().unwrap().pools, 0);
            assert_eq!(desk.live(), ["wl_surface"]);
            drop(shadow);
            desk.end();
        }
    }
}

#[test]
fn a_dead_display_is_never_called_again() {
    // Marked dead by winit's teardown, the socket still open.
    let Some(desk) = Desk::new(&MUTTER) else { return };
    let mut shadow = desk.shadow(None);
    desk.present(&mut shadow, &FLOATS);
    let before = desk.shared.lock().unwrap().requests;
    crate::platform::layer_shell::SharedGlobals::mark_display_dead(desk.host.display().id().as_ptr() as usize);
    assert!(!shadow.pending(&Facts { maximized: true, ..FLOATS }));
    assert!(shadow.sync(&Facts { maximized: true, ..FLOATS }));
    drop(shadow);
    desk.host.roundtrip().unwrap();
    assert_eq!(desk.shared.lock().unwrap().requests, before, "no destroys, no detach");
    desk.end();

    // Gone, and its `wl_display` closed before the shadow drops.
    let Some(desk) = Desk::new(&MUTTER) else { return };
    let mut shadow = desk.shadow(None);
    desk.present(&mut shadow, &FLOATS);
    desk.server.shutdown(std::net::Shutdown::Both).unwrap();
    host_read_once(&desk.host);
    assert!(shadow.sync(&Facts { spec: ShadowSpec { active: false, ..SPEC }, ..FLOATS }));
    let Desk { host, window, thread, .. } = desk;
    drop(window);
    drop(host);
    drop(shadow);
    thread.join().unwrap();
}

//! A window's shadow on the display: four `wl_subsurface`s below its `wl_surface`, on winit's
//! own `wl_display`.
//!
//! They are synchronized, so whatever is sent for them waits for the window's next
//! `wl_surface.commit` and lands with that frame. Nothing here commits the window's surface.

use std::fs::File;
use std::os::fd::AsFd;
use std::os::unix::fs::FileExt;
use std::sync::Arc;

use wayland_backend::client::ObjectId;
use wayland_client::Proxy;
use wayland_client::protocol::wl_buffer::WlBuffer;
use wayland_client::protocol::wl_region::WlRegion;
use wayland_client::protocol::wl_shm_pool::WlShmPool;
use wayland_client::protocol::wl_subsurface::WlSubsurface;
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_protocols::wp::viewporter::client::wp_viewport::WpViewport;
use winit::raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle};

use super::policy::{self, Facts, ShadowSpec, State, Step};
use super::raster::{self, Sheet, Strip};
use crate::platform::layer_shell::{BufferHeld, SharedGlobals};

/// How many shadows may wait for the compositor to let go of them. It holds one or two; one that
/// holds more isn't taking frames either.
const IMAGES: usize = 4;

/// One window's shadow. Dropped strictly before the window and its `wl_surface`.
pub(crate) struct SurfaceShadow {
    globals: Arc<SharedGlobals>,
    /// winit's surface. None once closed.
    parent: Option<WlSurface>,
    state: State,
    sides: Option<[Side; 4]>,
    /// Where the sides are placed, as last sent.
    placed: Option<[Strip; 4]>,
    images: Vec<Image>,
    /// The change a frame was last asked for, so that one frame is asked for and not one a turn.
    /// None again once a frame came for it, whether or not it could be made.
    asked: Option<Step>,
}

/// One strip's surface.
struct Side {
    surface: WlSurface,
    subsurface: WlSubsurface,
    viewport: Option<WpViewport>,
}

impl Side {
    fn new(globals: &SharedGlobals, parent: &WlSurface) -> Option<Side> {
        Self::made_of(globals, parent, |surface| globals.attach_subsurface(surface, parent), || globals.create_region())
    }

    /// `new`, given what makes its subsurface and its input region. Either may fail, and the
    /// display may die between any two of them: what there is by then is given back.
    fn made_of(
        globals: &SharedGlobals,
        parent: &WlSurface,
        subsurface: impl FnOnce(&WlSurface) -> Option<WlSubsurface>,
        region: impl FnOnce() -> Option<WlRegion>,
    ) -> Option<Side> {
        let surface = globals.create_shadow_surface()?;
        let Some(subsurface) = subsurface(&surface) else {
            if globals.is_dead() {
                std::mem::forget(surface);
            } else {
                surface.destroy();
            }
            return None;
        };
        let mut side = Side { surface, subsurface, viewport: None };
        let Some(input) = region() else {
            side.release(globals.is_dead());
            return None;
        };
        side.subsurface.place_below(parent);
        // An empty region: the pointer goes through to whatever is behind the shadow.
        side.surface.set_input_region(Some(&input));
        input.destroy();
        side.viewport = globals.create_shadow_viewport(&side.surface);
        Some(side)
    }

    fn release(self, dead: bool) {
        if dead {
            std::mem::forget(self);
            return;
        }
        if let Some(viewport) = self.viewport {
            viewport.destroy();
        }
        self.subsurface.destroy();
        self.surface.destroy();
    }
}

/// The four strips' pixels in one memory file.
struct Image {
    file: File,
    pool: WlShmPool,
    buffers: [WlBuffer; 4],
    held: [BufferHeld; 4],
    sheet: Sheet,
}

impl Image {
    /// `bytes` are `sheet`'s, all of them.
    fn new(globals: &SharedGlobals, sheet: Sheet, bytes: &[u8]) -> Option<Image> {
        let fd = crate::platform::wayland::drag_source::icon::shm::create_shm_fd(bytes)?;
        let pool = globals.create_shadow_pool(fd.as_fd(), sheet.bytes)?;
        let held: [BufferHeld; 4] = Default::default();
        let buffers = std::array::from_fn(|side| {
            let plane = sheet.planes[side];
            globals.create_shadow_buffer(&pool, plane.offset, plane.size, plane.stride, held[side].clone())
        });
        Some(Image { file: File::from(fd), pool, buffers, held, sheet })
    }

    fn held(&self) -> bool {
        self.held.iter().any(BufferHeld::get)
    }

    fn release(self, dead: bool) {
        if dead {
            std::mem::forget((self.pool, self.buffers));
            return;
        }
        for buffer in &self.buffers {
            buffer.destroy();
        }
        self.pool.destroy();
    }
}

impl SurfaceShadow {
    /// The shadow of a winit window, asking the compositor who draws decorations. None off
    /// Wayland and when the display has failed.
    pub(crate) fn for_window(window: &winit::window::Window) -> Option<Self> {
        let forced = crate::titlebar::linux::forced(crate::env::var("RUNE_WAYLAND_CSD_SHADOW").as_deref());
        Self::from_raw_handles(
            window.display_handle().ok()?.as_raw(),
            window.window_handle().ok()?.as_raw(),
            forced,
        )
    }

    #[allow(unsafe_code)]
    pub(super) fn from_raw_handles(
        display: RawDisplayHandle,
        window: RawWindowHandle,
        forced: Option<bool>,
    ) -> Option<Self> {
        let (RawDisplayHandle::Wayland(display), RawWindowHandle::Wayland(window)) = (display, window) else {
            return None;
        };
        let globals = SharedGlobals::acquire_display(display)?;
        // SAFETY: a live `wl_surface` winit owns; the shadow drops strictly before its window.
        let id = unsafe { ObjectId::from_ptr(WlSurface::interface(), window.surface.as_ptr().cast()) }.ok()?;
        let parent = WlSurface::from_id(globals.conn(), id).ok()?;
        let mut state = State::default();
        state.probed(policy::supported(forced, || globals.has_xdg_decoration_manager()));
        Some(Self { globals, parent: Some(parent), state, sides: None, placed: None, images: Vec::new(), asked: None })
    }

    #[cfg(test)]
    pub(super) fn state(&self) -> State {
        self.state
    }

    /// `Side::made_of` for this window, true when it made one, which it gives back.
    #[cfg(test)]
    pub(super) fn try_side(
        &self,
        subsurface: impl FnOnce(&SharedGlobals, &WlSurface, &WlSurface) -> Option<WlSubsurface>,
        region: impl FnOnce(&SharedGlobals) -> Option<WlRegion>,
    ) -> bool {
        let (globals, parent) = (&*self.globals, self.parent.as_ref().unwrap());
        Side::made_of(globals, parent, |surface| subsurface(globals, surface, parent), || region(globals))
            .map(|side| side.release(globals.is_dead()))
            .is_some()
    }

    /// Whether the shadow on screen isn't yet the one `facts` ask for.
    pub(crate) fn pending(&self, facts: &Facts) -> bool {
        self.state.step(facts) != Step::Keep && !self.globals.is_dead()
    }

    /// Whether to ask for a frame so that the shadow follows `facts`. True once for each change
    /// until [`Self::sync`] runs, and then again if that couldn't make it.
    pub(crate) fn wants_frame(&mut self, facts: &Facts) -> bool {
        let step = self.state.step(facts);
        if step == Step::Keep {
            self.asked = None;
            return false;
        }
        self.asked.replace(step) != Some(step)
    }

    /// Sends what `facts` change of the shadow, just before the window's own commit. Nothing is
    /// painted or sent for a window like the last one. False when the compositor holds every
    /// image, and the shadow is owed to a later frame.
    pub(crate) fn sync(&mut self, facts: &Facts) -> bool {
        self.asked = None;
        let step = self.state.step(facts);
        if step == Step::Keep {
            return true;
        }
        if self.globals.is_dead() {
            return true;
        }
        match step {
            Step::Keep => {}
            Step::Unmap => self.unmap(),
            Step::Map(spec) => match self.map(&spec) {
                Some(true) => {}
                Some(false) => return false,
                None => {
                    self.let_go();
                    self.state.failed();
                    return true;
                }
            },
        }
        self.state.done(step);
        true
    }

    /// Paints and attaches `spec`. `Some(false)` when no image is free, None when the compositor
    /// or the system lacks something, or the window is past any size there are pixels for.
    fn map(&mut self, spec: &ShadowSpec) -> Option<bool> {
        if self.sides.is_none() {
            self.sides = Some(self.make_sides()?);
            self.placed = None;
        }
        let sides = self.sides.as_ref()?;
        let strips = raster::strips(spec.size);
        // Without a viewport a buffer covers whole units: whole pixels of the next scale up.
        let whole = if sides.iter().all(|side| side.viewport.is_some()) {
            None
        } else if sides[0].surface.version() >= 3 {
            Some(spec.scale.ceil().max(1.0) as i32)
        } else {
            Some(1)
        };
        let sheet = Sheet::new(&strips, whole.map_or(spec.scale, |n| n as f32), whole)?;

        self.globals.drain_shadow_events();
        // One of another size will not do again.
        for at in (0..self.images.len()).rev() {
            if !self.images[at].held() && self.images[at].sheet != sheet {
                self.images.swap_remove(at).release(false);
            }
        }
        let free = self.images.iter().position(|image| !image.held());
        if free.is_none() && self.images.len() >= IMAGES {
            return Some(false);
        }

        let mut bytes = vec![0; usize::try_from(sheet.bytes).ok()?];
        for (strip, plane) in strips.iter().zip(sheet.planes) {
            raster::paint(spec, strip, plane.size, &mut bytes[plane.offset as usize..]);
        }
        let image = match free {
            Some(at) => {
                self.images[at].file.write_all_at(&bytes, 0).ok()?;
                &self.images[at]
            }
            None => {
                self.images.push(Image::new(&self.globals, sheet, &bytes)?);
                self.images.last()?
            }
        };

        for (n, (side, strip)) in sides.iter().zip(&strips).enumerate() {
            if self.placed.is_none_or(|placed| placed[n] != *strip) {
                side.subsurface.set_position(strip.x, strip.y);
                if let Some(viewport) = &side.viewport {
                    viewport.set_destination(strip.width, strip.height);
                }
            }
            if let Some(scale) = whole
                && side.surface.version() >= 3
            {
                side.surface.set_buffer_scale(scale);
            }
            side.surface.attach(Some(&image.buffers[n]), 0, 0);
            image.held[n].set();
            if side.surface.version() >= 4 {
                let (width, height) = sheet.planes[n].size;
                side.surface.damage_buffer(0, 0, width, height);
            } else {
                side.surface.damage(0, 0, i32::MAX, i32::MAX);
            }
            side.surface.commit();
        }
        self.placed = Some(strips);
        Some(true)
    }

    fn make_sides(&self) -> Option<[Side; 4]> {
        let parent = self.parent.as_ref()?;
        let mut made = Vec::with_capacity(4);
        for _ in 0..4 {
            let Some(side) = Side::new(&self.globals, parent) else { break };
            made.push(side);
        }
        made.try_into()
            .map_err(|made: Vec<Side>| made.into_iter().for_each(|side| side.release(self.globals.is_dead())))
            .ok()
    }

    /// Takes the strips off the screen. They stay for when the window floats again.
    fn unmap(&mut self) {
        for side in self.sides.iter().flatten() {
            side.surface.attach(None, 0, 0);
            side.surface.commit();
        }
    }

    /// Gives back everything on the display.
    fn let_go(&mut self) {
        let dead = self.globals.is_dead();
        let owned = self.sides.is_some() || !self.images.is_empty();
        for side in self.sides.take().into_iter().flatten() {
            side.release(dead);
        }
        for image in self.images.drain(..) {
            image.release(dead);
        }
        self.placed = None;
        if owned && !dead {
            self.globals.flush_blur();
        }
    }
}

impl Drop for SurfaceShadow {
    fn drop(&mut self) {
        if !self.state.close() {
            return;
        }
        self.let_go();
        let parent = self.parent.take();
        if self.globals.is_dead() {
            std::mem::forget(parent);
        }
    }
}

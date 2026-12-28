//! A Wayland window's client-side shadow (`WindowOptions::wayland_csd_shadow`): what the window
//! is now, told to `platform::wayland::csd_shadow` before each frame it presents, and a frame
//! asked for when something the shadow shows changed and nothing else drew one.

use super::Host;
use crate::platform::wayland::backdrop::region::logical_surface_size;
use crate::platform::wayland::csd_shadow::SurfaceShadow;
use crate::platform::wayland::csd_shadow::policy::{Facts, ShadowSpec};
use crate::runtime::RuntimeCore;
use crate::window::surface::Win;

/// The window as its next frame shows it.
fn facts(win: &Win, rt: &RuntimeCore, visible: bool) -> Facts {
    let (radius, continuous) = rt.window_corner_radius();
    let scale = rt.window_scale();
    Facts {
        own_frame: !winit::platform::wayland::WindowExtWayland::has_client_side_frame(&*win.window),
        visible,
        maximized: rt.is_maximized(),
        full_screen: rt.is_full_screen(),
        tiled: rt.window_manager_state().tiled_edges.is_some_and(|edges| edges.any()),
        spec: ShadowSpec {
            size: logical_surface_size((win.config.width, win.config.height), scale),
            scale,
            radius,
            continuous,
            active: rt.window_has_focus(),
            dark: rt.window_ground_dark(),
        },
    }
}

/// Brings the shadow of a window about to present up to date, so that both land with one commit.
/// The first call asks the compositor who draws decorations.
pub(in crate::window) fn sync_frame(win: &mut Win, rt: &RuntimeCore, visible: bool) {
    if win.native.wayland_shadow.is_none() {
        win.native.wayland_shadow = SurfaceShadow::for_window(&win.window);
    }
    let facts = facts(win, rt, visible);
    let Some(shadow) = win.native.wayland_shadow.as_mut() else { return };
    if !shadow.sync(&facts) {
        // The compositor holds every image: again with the window's next frame, which the
        // callback of this one paces, and in full, as nothing else of it need have changed.
        ask_for_frame(win);
    }
}

fn ask_for_frame(win: &mut Win) {
    win.timer_frame.no_longer_quiet();
    win.loop_frame.touched();
    win.request_redraw();
}

/// Brings the shadow of a window the CPU draws up to date with no frame to go with it: the
/// surface is committed as it is. While the compositor holds every image the window looks again
/// after a refresh interval, as nothing it sent has a frame callback to wait for.
#[cfg(target_os = "linux")]
pub(in crate::window) fn sync_resting(win: &mut Win, rt: &RuntimeCore, visible: bool) {
    let facts = facts(win, rt, visible);
    let Some(shadow) = win.native.wayland_shadow.as_mut().filter(|shadow| shadow.pending(&facts)) else { return };
    if shadow.sync(&facts) {
        win.native.mode.commit_surface();
    } else if win.backoff.deadline().is_none() {
        crate::window::cpu_first::frame_host::backoff_to_refresh(win);
    }
}

impl Host {
    /// At a turn's end: a window that has presented and whose shadow should change with no frame
    /// of its own coming (it lost the keyboard, or was tiled at the size it had). A window the
    /// CPU draws commits its surface for it. One on the GPU draws a frame, as its driver commits
    /// the surface and nothing else may between its requests.
    pub(in crate::window) fn poll_wayland_csd_shadow(&mut self) {
        if !self.wayland || !self.options.has_wayland_csd_shadow() {
            return;
        }
        let shown = self.life.shown();
        let Some(win) = self.win.as_mut().filter(|win| win.native.wayland_shadow.is_some()) else { return };
        let size = win.window.inner_size();
        // On its way to another size, it presents at that size.
        if (size.width, size.height) != (win.config.width, win.config.height) {
            return;
        }
        let visible = shown && !win.minimized();
        #[cfg(target_os = "linux")]
        if win.native.mode.cpu_draws() {
            sync_resting(win, self.app.rt(), visible);
            return;
        }
        let facts = facts(win, self.app.rt(), visible);
        if win.native.wayland_shadow.as_mut().is_some_and(|shadow| shadow.wants_frame(&facts)) {
            ask_for_frame(win);
        }
    }
}

//! Whether a window has a client-side shadow, and which one.

/// Everything a shadow's pixels depend on. Equal specs are the same shadow, and nothing is
/// painted or sent for one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ShadowSpec {
    /// The window, in surface-local units.
    pub(crate) size: (i32, i32),
    /// Device pixels per unit.
    pub(crate) scale: f32,
    /// The window's corner radius in units, and whether its corners are continuous.
    pub(crate) radius: f32,
    pub(crate) continuous: bool,
    /// The window has the keyboard.
    pub(crate) active: bool,
    /// The window's ground is dark, so the line around it is light.
    pub(crate) dark: bool,
}

/// The window as it is now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Facts {
    /// The app draws the window's whole frame. A client-side frame has a shadow of its own.
    pub(crate) own_frame: bool,
    pub(crate) visible: bool,
    pub(crate) maximized: bool,
    pub(crate) full_screen: bool,
    pub(crate) tiled: bool,
    pub(crate) spec: ShadowSpec,
}

impl Facts {
    /// The shadow this window should have.
    pub(crate) fn shadow(&self) -> Option<ShadowSpec> {
        let floats = !self.maximized && !self.full_screen && !self.tiled;
        let ShadowSpec { size, scale, radius, .. } = self.spec;
        // Not a number is never equal to itself, and would be painted anew every frame.
        let drawable = size.0 > 0 && size.1 > 0 && scale.is_finite() && scale > 0.0 && radius.is_finite();
        (self.own_frame && self.visible && floats && drawable).then_some(self.spec)
    }
}

/// Where a window's shadow stands with the compositor.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) enum State {
    /// The compositor hasn't been asked who draws decorations.
    #[default]
    Unprobed,
    /// Not this window's to draw, or the compositor lacks what it takes. For good.
    Unsupported,
    /// Its to draw, and not on screen.
    Unmapped,
    /// On screen, or it will be with the window's next commit.
    Mapped(ShadowSpec),
    /// The window's surface is going. For good.
    Closed,
}

/// What the wire has to do for a window's facts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Step {
    Keep,
    Map(ShadowSpec),
    Unmap,
}

impl State {
    /// The answer to who draws decorations.
    pub(crate) fn probed(&mut self, supported: bool) {
        if *self == State::Unprobed {
            *self = if supported { State::Unmapped } else { State::Unsupported };
        }
    }

    pub(crate) fn step(&self, facts: &Facts) -> Step {
        match (*self, facts.shadow()) {
            (State::Unprobed | State::Unsupported | State::Closed, _) => Step::Keep,
            (State::Unmapped, Some(spec)) => Step::Map(spec),
            (State::Unmapped, None) => Step::Keep,
            (State::Mapped(now), Some(spec)) if now == spec => Step::Keep,
            (State::Mapped(_), Some(spec)) => Step::Map(spec),
            (State::Mapped(_), None) => Step::Unmap,
        }
    }

    /// The wire did `step`.
    pub(crate) fn done(&mut self, step: Step) {
        match (*self, step) {
            (State::Unmapped | State::Mapped(_), Step::Map(spec)) => *self = State::Mapped(spec),
            (State::Mapped(_), Step::Unmap) => *self = State::Unmapped,
            _ => {}
        }
    }

    /// The compositor turned out to lack something the shadow needs.
    pub(crate) fn failed(&mut self) {
        if *self != State::Closed {
            *self = State::Unsupported;
        }
    }

    /// The window's surface is going. False when it already went.
    pub(crate) fn close(&mut self) -> bool {
        std::mem::replace(self, State::Closed) != State::Closed
    }
}

/// Whether shadows are the client's to draw: `forced` is what `RUNE_WAYLAND_CSD_SHADOW` says
/// (`titlebar::linux::forced`), and `compositor_decorates` whether the compositor offers
/// `zxdg_decoration_manager_v1`. Not whether this window asked for decorations: a borderless
/// window reports client-side ones everywhere, and Hyprland, KWin and the like shadow it.
pub(crate) fn supported(forced: Option<bool>, compositor_decorates: impl FnOnce() -> bool) -> bool {
    forced.unwrap_or_else(|| !compositor_decorates())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SPEC: ShadowSpec =
        ShadowSpec { size: (800, 600), scale: 1.0, radius: 0.0, continuous: false, active: true, dark: true };
    const FLOATS: Facts =
        Facts { own_frame: true, visible: true, maximized: false, full_screen: false, tiled: false, spec: SPEC };

    fn off() -> [Facts; 11] {
        [
            Facts { own_frame: false, ..FLOATS },
            Facts { visible: false, ..FLOATS },
            Facts { maximized: true, ..FLOATS },
            Facts { full_screen: true, ..FLOATS },
            Facts { tiled: true, ..FLOATS },
            Facts { spec: ShadowSpec { size: (0, 600), ..SPEC }, ..FLOATS },
            Facts { spec: ShadowSpec { size: (800, 0), ..SPEC }, ..FLOATS },
            Facts { spec: ShadowSpec { scale: 0.0, ..SPEC }, ..FLOATS },
            Facts { spec: ShadowSpec { scale: f32::INFINITY, ..SPEC }, ..FLOATS },
            Facts { spec: ShadowSpec { radius: f32::NAN, ..SPEC }, ..FLOATS },
            Facts { spec: ShadowSpec { radius: f32::INFINITY, ..SPEC }, ..FLOATS },
        ]
    }

    #[test]
    fn only_a_visible_floating_window_with_its_own_frame_has_a_shadow() {
        assert_eq!(FLOATS.shadow(), Some(SPEC));
        for facts in off() {
            assert!(facts.shadow().is_none(), "{facts:?}");
        }
    }

    #[test]
    fn every_state_answers_every_window() {
        let other = ShadowSpec { active: false, ..SPEC };
        for state in [State::Unprobed, State::Unsupported, State::Closed] {
            assert_eq!(state.step(&FLOATS), Step::Keep, "{state:?} draws nothing");
            for facts in off() {
                assert_eq!(state.step(&facts), Step::Keep);
            }
        }
        assert_eq!(State::Unmapped.step(&FLOATS), Step::Map(SPEC));
        assert_eq!(State::Mapped(SPEC).step(&FLOATS), Step::Keep);
        assert_eq!(State::Mapped(other).step(&FLOATS), Step::Map(SPEC), "a focus change is another shadow");
        for facts in off() {
            assert_eq!(State::Unmapped.step(&facts), Step::Keep);
            assert_eq!(State::Mapped(SPEC).step(&facts), Step::Unmap);
        }
    }

    #[test]
    fn transitions_follow_the_wire_and_the_ends_are_final() {
        let mut state = State::default();
        state.done(Step::Map(SPEC));
        assert_eq!(state, State::Unprobed, "nothing maps before the probe");
        state.probed(true);
        assert_eq!(state, State::Unmapped);
        state.probed(false);
        assert_eq!(state, State::Unmapped, "asked once");
        state.done(Step::Unmap);
        assert_eq!(state, State::Unmapped);
        state.done(Step::Map(SPEC));
        assert_eq!(state, State::Mapped(SPEC));
        state.done(Step::Keep);
        assert_eq!(state, State::Mapped(SPEC));
        state.done(Step::Unmap);
        assert_eq!(state, State::Unmapped);

        state.failed();
        assert_eq!(state, State::Unsupported);
        state.done(Step::Map(SPEC));
        assert_eq!(state, State::Unsupported);

        assert!(state.close());
        assert!(!state.close(), "closed once");
        state.failed();
        state.probed(true);
        state.done(Step::Map(SPEC));
        assert_eq!(state, State::Closed);
    }

    #[test]
    fn the_compositor_decides_unless_the_environment_does() {
        assert!(supported(None, || false), "Mutter leaves decorations to its clients");
        assert!(!supported(None, || true), "KWin, Hyprland, sway and niri keep their say");
        assert!(supported(Some(true), || panic!("not asked")));
        assert!(!supported(Some(false), || panic!("not asked")));
    }
}

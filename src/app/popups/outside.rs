//! What a press outside a list lands on.
use super::*;

/// Beside a menu, a right-click on the docked sidebar or toolbar closes it and goes on to what
/// is under it. A terminal may send Shift+right-click to the running program, so it gets none.
pub(super) fn layer(s: &Workspace, panel: &crate::app::panel::Panel) -> El {
    let mut outside = dismiss_layer();
    if panel.is_context_menu()
        && !crate::app::settings_kit::has_settings_ancestor(panel)
        && s.overlay.is_none()
    {
        let switch = || {
            el().on_secondary_press(|s: &mut Workspace, _, tx| dismiss(s, tx))
                .modal_secondary_repost(true)
        };
        if s.effective_sidebar_open() {
            outside = outside.child(
                switch()
                    .pin(Some(0.), Some(0.), None, Some(0.))
                    .w(crate::app::sidebar::width(s)),
            );
        }
        let bar = crate::app::toolbar_reveal::row_height(s);
        if bar > 0. {
            outside = outside.child(switch().absolute(0., 0.).w_full().h(bar));
        }
    }
    outside
}

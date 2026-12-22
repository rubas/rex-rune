//! Our tests beside those of `wiring_tests.rs`.
use super::*;

#[test]
fn overlay_actions_are_local_and_wired_with_next_waiting_preserved() {
    let (ws, _) = tabbed_workspace("split");
    for action in [
        crate::app::overlay::ANSWER_STACK_TOGGLE,
        crate::app::overlay::ANSWER_STACK_NEXT,
        crate::app::overlay::ANSWER_STACK_PREV,
        crate::app::overlay::ANSWER_STACK_JUMP,
        crate::app::overlay::QUICK_PREVIEW_TOGGLE,
    ] {
        let spec = actions::find(action).expect(action);
        assert!(matches!(spec.remote(), Remote::Never(_)), "{action}");
        assert!(spec.requires_person(), "{action}");
    }
    assert!(
        actions::find(crate::app::overlay::ANSWER_STACK_TOGGLE)
            .unwrap()
            .global()
    );
    assert!(actions::find(actions::NEXT_WAITING).is_some());
    assert!(
        ws.shortcut_chords(actions::NEXT_WAITING, &Value::Null)
            .is_empty()
    );
    assert!(
        !ws.shortcut_chords(crate::app::overlay::ANSWER_STACK_TOGGLE, &Value::Null)
            .is_empty()
    );
    assert!(
        !ws.shortcut_chords(crate::app::overlay::QUICK_PREVIEW_TOGGLE, &Value::Null)
            .is_empty()
    );
    assert!(
        !ws.shortcut_chords("client.project.open", &Value::Null)
            .is_empty()
    );
}

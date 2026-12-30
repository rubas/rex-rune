//! The shortcuts of the actions in `app/actions/ours.rs`.
use super::*;

/// Those with one key on every platform, `mod` for its main modifier.
const ACTIONS: &[(&str, &str)] = &[
    ("mod+alt+b", "client.sidebar.mode"),
    ("mod+shift+j", "client.answer_stack.toggle"),
    ("mod+shift+k", "client.answer_stack.prev"),
    ("mod+alt+o", "client.quick_preview.toggle"),
    ("mod+shift+o", "client.project.open"),
    ("mod+alt+p", "client.tab.pin"),
    ("mod+alt+w", "client.slot.tuck"),
];

pub(super) fn extend(
    bindings: &mut Vec<Binding>,
    platform: DefaultPlatform,
    primary: &str,
    canonical: impl Fn(String) -> String,
) {
    for (keys, action) in ACTIONS {
        bindings.push(Binding::new(
            [canonical(keys.replacen("mod", primary, 1))],
            *action,
        ));
    }
    if platform == DefaultPlatform::Linux {
        bindings.push(Binding::new(["ctrl+shift+m"], "pane.voice_note"));
        bindings.push(Binding::new(["ctrl+alt+m"], "client.voice_task"));
    }
    for direction in ["left", "right", "up", "down"] {
        bindings.push(
            Binding::new(
                [canonical(format!("{primary}+alt+shift+{direction}"))],
                "client.slot.swap_direction",
            )
            .args(json!({"direction": direction})),
        );
    }
    // The rows the list by state numbers.
    for index in 1..=9 {
        bindings.push(
            Binding::new([format!("{primary}+{index}")], "client.terminal.goto")
                .args(json!({"index": index})),
        );
    }
    for index in 1..=3 {
        bindings.push(
            Binding::new(
                [canonical(format!("{primary}+alt+{index}"))],
                "client.answer_stack.jump",
            )
            .args(json!({"index": index})),
        );
    }
}

//! Keys while Answer Stack or Quick Preview is open.
use super::*;

pub(super) fn overlay_matches_char(ev: &KeyEvent, tx: &Tx, wanted: char) -> bool {
    match &ev.key {
        Key::Command(c) => c.eq_ignore_ascii_case(&wanted),
        Key::Text(t) => {
            t.chars().count() == 1
                && t.chars()
                    .next()
                    .is_some_and(|c| c.eq_ignore_ascii_case(&wanted))
        }
        _ => tx
            .key_base()
            .is_some_and(|c| c.eq_ignore_ascii_case(&wanted)),
    }
}

pub(in crate::app) fn overlay_key(
    s: &mut Workspace,
    ev: &KeyEvent,
    tx: &mut Tx,
    window_key: Option<crate::app::platform::keys::WindowMenuKey>,
) -> bool {
    use crate::app::platform::keys::{WindowMenuKey, modifiers_on};
    let command = rex_rune::keymap::command_key();
    let mods = modifiers_on(ev.mods, command);
    let input = Input::from_tx(ev, tx);
    let identity = input.identity();
    if !input.repeat {
        s.bindings.consumed.remove(&identity);
    }
    if input.repeat && s.bindings.consumed.get(&identity) == Some(&true) {
        return true;
    }
    let shift_esc = ev.key == Key::Escape
        && mods
            == Modifiers {
                shift: true,
                ..Default::default()
            };
    let close_chord = window_key == Some(WindowMenuKey::Close)
        || (!command
            && mods
                == Modifiers {
                    ctrl: true,
                    shift: true,
                    ..Default::default()
                }
            && overlay_matches_char(ev, tx, 'w'));
    if shift_esc || close_chord {
        s.bindings.consumed.insert(identity, true);
        s.close_overlay(tx);
        return true;
    }
    let promote_mods = if command {
        Modifiers {
            logo: true,
            ..Default::default()
        }
    } else {
        Modifiers {
            ctrl: true,
            ..Default::default()
        }
    };
    let open_tab = Modifiers {
        shift: true,
        ..promote_mods
    };
    let answering = s.is_answer_stack_open();
    if ev.key == Key::Enter && mods == if answering { open_tab } else { promote_mods } {
        s.bindings.consumed.insert(identity, true);
        s.promote_overlay(tx);
        return true;
    }
    // Also where there is no bar to switch to: it would confirm the dialog.
    if ev.key == Key::Enter && mods == promote_mods {
        s.bindings.consumed.insert(identity, true);
        s.switch_answer_stack_typing(tx);
        return true;
    }
    let page = mods == promote_mods && overlay_matches_char(ev, tx, 'r');
    if page && answering && s.switch_page(tx) {
        s.bindings.consumed.insert(identity, true);
        return true;
    }
    dispatch_over(s, ev, tx, true, true)
}

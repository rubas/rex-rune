//! Keyboard: workspace shortcuts first, then every other key to the focused pane's PTY.
//! Terminals never take Rune focus. With nothing focused Rune offers a key to the window's
//! default button, then to `on_key`, then to Tab traversal, Space/Return presses and
//! scrolling. So no default button may exist outside an open modal (the main view has none),
//! and `on_key` takes every key it forwards.
use super::{
    actions,
    bindings::{Context, Input, Step},
    keys::{self, Action},
    panel::{Intent, PanelKind},
    workspace::{HostId, Workspace},
};
use rex_rune::{
    connection::Command,
    keymap::{Chord, Key as BindingKey, Modifiers},
};
use rune::{Ime, Key, KeyEvent, PhysicalKeyCode as Code, Tx};

mod offered;
mod overlay_keys;
mod switching;
use offered::Offered;
pub(super) use overlay_keys::overlay_key;
use switching::*;
pub(super) use switching::{consume_key, switching};

const COPY_BLOCK_CHORD: Chord = Chord {
    modifiers: Modifiers {
        ctrl: true,
        alt: false,
        shift: false,
        logo: false,
    },
    key: BindingKey::Character('v'),
};

/// The platform's shortcut modifier: Control, or Command on a Mac.
fn ctrl(ev: &KeyEvent) -> bool {
    super::platform::keys::primary(ev.mods)
}

fn space(ev: &KeyEvent, tx: &Tx) -> bool {
    tx.physical_key() == Some(Code::Space)
        || ev.is_command(' ')
        || matches!(&ev.key, Key::Text(t) if t == " ")
}

/// Global actions also reach fields and dialogs. Matching is still data-driven.
pub fn global_key(s: &mut Workspace, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if s.recording().is_some() {
        return super::recorder::key(s, ev, tx);
    }
    if unnamed_chord(tx) {
        return take_unnamed_chord(s, ev, tx);
    }
    dispatch(s, ev, tx, true)
}

/// [`global_key`] once a popup's own keys passed the key on, so a paste goes to its field.
fn popup_key(s: &mut Workspace, ev: &KeyEvent, tx: &mut Tx) -> bool {
    dispatch_over(s, ev, tx, true, true)
}

fn dispatch(s: &mut Workspace, ev: &KeyEvent, tx: &mut Tx, global_only: bool) -> bool {
    dispatch_over(s, ev, tx, global_only, false)
}

/// [`dispatch`], for `overlay` also with the actions of what shows above the tabs.
fn dispatch_over(
    s: &mut Workspace,
    ev: &KeyEvent,
    tx: &mut Tx,
    global_only: bool,
    overlay: bool,
) -> bool {
    // No shortcut is a lock or layout-switch key's, and none waiting for its next key ends
    // on one. A focused field gets here through `global_key`, without `on_key`.
    if keyboard_state_key(&ev.key) {
        return false;
    }
    let input = Input::from_tx(ev, tx);
    let identity = input.identity();
    // A modal may have taken the previous release; a fresh press starts a new hold.
    if !input.repeat {
        s.bindings.consumed.remove(&identity);
    }
    if input.repeat && s.bindings.consumed.get(&identity) == Some(&true) {
        return true;
    }
    let context = Context {
        host: s.hosts[s.active].id,
        session: s.model().selected.clone(),
        pane: s.focused_block(),
        panel: s.panel.is_some(),
        focus: tx
            .focused()
            .filter(|key| *key != TERMINAL_FOCUS)
            .map(str::to_owned),
        generation: s.keymap_generation,
        server_revision: s.model().keymap_revision,
        connected: s.model().connected,
        layer: s.keymap_for(s.active).layer,
    };
    if s.bindings.context.as_ref() != Some(&context) {
        s.bindings.adopt_modes(context.owner());
        s.bindings.sequence.clear();
        s.bindings.context = Some(context);
    }
    let model = &s.hosts[s.active].model;
    // The keymap in effect for the session on screen: its host's own, or this computer's
    // config layered over it. Read from the fields it needs, so `s.bindings` stays free.
    let effective = super::home::effective(
        &s.hosts,
        &s.home,
        &s.settings,
        &s.local_keymap,
        s.keymap_generation,
        s.active,
    );
    let scope = effective.scope;
    let map = effective.resolved;
    let modes = effective.modes();
    let exclusive = s
        .bindings
        .modes
        .iter()
        .any(|(name, _)| modes.iter().any(|m| m.name == *name && m.exclusive));
    let in_mode = !s.bindings.modes.is_empty();
    s.bindings.mode_map = in_mode.then(|| super::bindings::mode_map(map, &s.bindings.modes, modes));
    let map = s.bindings.mode_map.as_ref().unwrap_or(map);
    let in_copy = s.overlay.is_none() && s.in_copy_mode();
    let text_focused = tx.text_focused();
    let overlay_open = s.panel.is_none() && s.overlay.is_some();
    let offered = Offered::of(s, text_focused);
    let term = s.active_terminal();
    let searching = s.panel.is_none() && !overlay_open && term.is_some_and(|t| t.search.is_some());
    let has_selection = term.is_some_and(super::term::Term::has_selection);
    let step = s.bindings.sequence.advance(map, input, |i| {
        let binding = &map.bindings[i].binding;
        if !offered.includes(binding, &s.local_keymap) {
            return false;
        }
        if !in_mode && binding.mode.is_some() {
            return false;
        }
        if binding.action == "linux.mode.block" {
            return !global_only;
        }
        if binding
            .args
            .as_ref()
            .is_some_and(|a| a["when"] == "searching")
            && !searching
        {
            return false;
        }
        match actions::classify_in(binding, scope) {
            actions::Kind::Local(spec) => {
                !global_only
                    || offered.in_panel(spec)
                    || spec.name == "pane.paste" && text_focused
                    || searching && matches!(spec.name, "client.find.next" | "client.find.previous")
                    || overlay
                        && overlay_open
                        && actions::is_overlay_action(spec.name, offered.answer_stack)
            }
            actions::Kind::Forward | actions::Kind::Server { .. } | actions::Kind::Home { .. } => {
                !global_only && !in_copy && model.connected
            }
            actions::Kind::Skip => false,
        }
    });
    match step {
        Step::None => {
            if exclusive && !global_only {
                s.bindings.consumed.insert(identity, true);
                true
            } else {
                false
            }
        }
        Step::Pending => {
            s.bindings.consumed.insert(identity, true);
            true
        }
        Step::Run { index, sequence } => {
            let candidate = &map.bindings[index];
            let binding = &candidate.binding;
            if binding.action == "linux.mode.block" {
                s.bindings.consumed.insert(identity, true);
                return true;
            }
            // The keys of a field and its popup come first. What they pass on comes back through
            // the window. Held, the key must not go on in a terminal that got the focus meanwhile.
            if binding.action == "pane.paste" && global_only && !overlay && !sequence {
                s.bindings.consumed.insert(identity, true);
                return false;
            }
            let copy_without_selection = binding.action == "pane.copy"
                && binding.keys.len() == 1
                && !in_copy
                && !has_selection;
            let copy_block_selection = binding.action == "pane.paste"
                && in_copy
                && !text_focused
                && candidate.chords.as_deref() == Some(&[COPY_BLOCK_CHORD]);
            // The winner still shadows lower bindings when the terminal or copy mode
            // handles its chord.
            if !sequence && !global_only && (copy_without_selection || copy_block_selection) {
                if exclusive {
                    s.bindings.consumed.insert(identity, true);
                    return true;
                }
                return false;
            }
            let binding = binding.clone();
            if !input.repeat {
                s.usage_log.action(&binding.action, "key");
            }
            // A shortcut rejected during pane selection must require a fresh press.
            let mut suppress_repeat = sequence || s.awaiting_pane();
            if let Some(mode) = binding.mode.as_deref()
                && !matches!(
                    binding.action.as_str(),
                    "client.mode.exit" | "client.mode.exit_all"
                )
                && let Some(index) = s
                    .bindings
                    .modes
                    .iter()
                    .rposition(|(name, _)| name == mode)
                    .filter(|index| s.bindings.modes[*index].1)
            {
                s.bindings.modes.remove(index);
                suppress_repeat = true;
            }
            match actions::classify_in(&binding, scope) {
                actions::Kind::Local(spec) => {
                    let consumed = suppress_repeat || !spec.repeats();
                    // A paste shortcut the text editor passed on belongs to the focused field.
                    if spec.name == "pane.paste" && text_focused {
                        s.bindings.consumed.insert(identity, consumed);
                        if s.composes_task() {
                            s.paste_into_task(tx);
                        } else {
                            tx.request_paste();
                        }
                        return true;
                    }
                    if spec.blocked_in_copy_mode() && (s.in_copy_mode() || switching(s)) {
                        s.bindings.consumed.insert(identity, true);
                        return true;
                    }
                    s.bindings.consumed.insert(identity, consumed);
                    actions::run(
                        s,
                        &binding.action,
                        binding.args.as_ref().unwrap_or(&serde_json::Value::Null),
                        tx,
                    )
                }
                actions::Kind::Forward => {
                    s.clear_focus_history_walk();
                    if suppress_repeat {
                        // Suppress held-tail repeats after completing the sequence.
                        // forward() still records the press in forwarded, so its release
                        // reaches client.key even though this identity is consumed.
                        s.bindings.consumed.insert(identity, true);
                    }
                    let prefix = binding.keys[..binding.keys.len() - 1].to_vec();
                    forward(s, ev, tx, prefix, false)
                }
                actions::Kind::Server { repeats } => {
                    if switching(s) {
                        s.bindings.consumed.insert(identity, true);
                        return true;
                    }
                    s.clear_focus_history_walk();
                    s.bindings
                        .consumed
                        .insert(identity, suppress_repeat || !repeats);
                    let mut request = rexrs::api::client::Action::new(binding.action).origin("key");
                    request.args = binding.args;
                    s.run_server_action(request);
                    true
                }
                actions::Kind::Home { repeats } => {
                    if switching(s) {
                        s.bindings.consumed.insert(identity, true);
                        return true;
                    }
                    s.clear_focus_history_walk();
                    s.bindings
                        .consumed
                        .insert(identity, suppress_repeat || !repeats);
                    s.run_home_action(binding.action, binding.args, "key");
                    true
                }
                actions::Kind::Skip => false,
            }
        }
    }
}

/// The row of Find a terminal that a key goes to by its number.
fn found_number(s: &Workspace, ev: &KeyEvent) -> Option<usize> {
    let panel = s
        .panel
        .as_ref()
        .filter(|p| matches!(p.kind, PanelKind::Terminals))?;
    let m = ev.mods;
    // Shift types the digits of some layouts.
    let number = match &ev.key {
        Key::Command(c) if ctrl(ev) && !m.alt => c.to_digit(10).map(|n| n as usize),
        Key::Text(t)
            if !(m.ctrl || m.cmd || m.logo || m.alt) && panel.inputs[0].text.is_empty() =>
        {
            t.parse().ok()
        }
        _ => None,
    };
    number.filter(|n| (1..=9).contains(n))
}

/// Keys a list popup (switcher, Commands, host step, pane menu) takes, from its field or root.
pub fn list_key(s: &mut Workspace, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if global_key(s, ev, tx) {
        return true;
    }
    if s.panel.as_ref().is_some_and(|p| p.rename.is_some()) {
        return rename_key(s, ev, tx);
    }
    match ev.key {
        Key::Left | Key::Right
            if s.panel
                .as_ref()
                .is_some_and(|p| matches!(p.kind, PanelKind::Window)) =>
        {
            if s.step_snooze_hour(ev.key == Key::Right) {
                tx.instant();
            }
        }
        Key::Up | Key::Down => {
            s.navigate_panel(if ev.key == Key::Up { -1 } else { 1 });
            tx.instant();
        }
        Key::Enter if ctrl(ev) && s.ports_target().is_some() => {
            use super::ports::PortAction;
            s.submit_port(
                if ev.mods.shift {
                    PortAction::Toggle
                } else {
                    PortAction::Alternate
                },
                tx,
            )
        }
        // Commands: the highlighted command's shortcut, in Settings.
        Key::Enter
            if ctrl(ev)
                && s.panel
                    .as_ref()
                    .is_some_and(|p| matches!(p.kind, PanelKind::Picker(false))) =>
        {
            s.edit_selected_shortcut(tx)
        }
        // The switcher: the highlighted session in a new workspace slot, to the right or,
        // with Shift, below.
        Key::Enter
            if ctrl(ev)
                && s.multi_server_enabled()
                && s.panel
                    .as_ref()
                    .is_some_and(|p| matches!(p.kind, PanelKind::Picker(true))) =>
        {
            let entries = s.entries();
            let Some(index) = s.highlighted_row(&entries) else {
                s.inform("That row is no longer in the list. Nothing was changed.");
                return true;
            };
            if let Some(Intent::Select(host, session)) = entries
                .get(index)
                .filter(|e| e.enabled)
                .map(|e| e.action.clone())
            {
                let axis = if ev.mods.shift {
                    rex_rune::slots::SplitAxis::Vertical
                } else {
                    rex_rune::slots::SplitAxis::Horizontal
                };
                let visit = super::navigation::Visit {
                    host: s.hosts[host].id,
                    session,
                    window: None,
                };
                s.perform(Intent::OpenInSplit(visit, axis), tx);
            }
        }
        Key::Enter => s.submit(tx),
        Key::Escape => s.cancel_panel(tx),
        Key::Function(2) => {
            let selected = s
                .panel
                .as_ref()
                .filter(|p| matches!(p.kind, PanelKind::Picker(true)));
            if let Some(Intent::Select(host, session)) =
                selected.and_then(|p| s.entries().get(p.selected).map(|e| e.action.clone()))
            {
                s.start_rename(host, session);
            }
        }
        // Tab was already reserved in lists: it never inserts filter text or reaches
        // the terminal. Activity uses it for its two-way choice, keeping field focus.
        Key::Tab => {
            if s.panel
                .as_ref()
                .is_some_and(|p| matches!(p.kind, PanelKind::Activity))
            {
                // Plain Tab or Shift Tab only: Ctrl Tab is the next tab across sessions,
                // and must not rearrange a list it merely fell through to.
                if !(ev.mods.ctrl || ev.mods.cmd || ev.mods.alt || ev.mods.logo) {
                    s.toggle_activity_view();
                    tx.instant();
                }
            } else if !ev.mods.shift {
                s.descend_directory();
            }
        }
        _ if ctrl(ev)
            && ev.mods.shift
            && space(ev, tx)
            && s.panel
                .as_ref()
                .is_some_and(|p| matches!(p.kind, PanelKind::Pane | PanelKind::Layer)) =>
        {
            s.close_panel(tx)
        }
        _ if let Some(number) = found_number(s, ev) => {
            consume_key(s, ev, tx);
            if !tx.key_repeat() {
                s.go_to_found(number, tx);
            }
        }
        // A host filter row toggles on plain Space, like a checkbox, and keeps the list open.
        _ if space(ev, tx) => {
            let filter = s
                .panel
                .as_ref()
                .is_some_and(|p| matches!(p.kind, PanelKind::HostFilter));
            if !filter || ev.mods.ctrl || ev.mods.cmd || ev.mods.alt || ev.mods.logo {
                return false;
            }
            if tx.key_repeat() {
                return true;
            }
            let target = s.panel.as_ref().map(|p| (p.selected, p.row.clone()));
            if let Some((selected, row)) = target {
                let entries = s.entries();
                let index = match &row {
                    Some((index, row)) if *index == selected => entries
                        .iter()
                        .position(|entry| entry.id.as_deref() == Some(row.as_str())),
                    _ => Some(selected),
                };
                use super::sidebar::Filter;
                match index
                    .and_then(|i| entries.get(i))
                    .filter(|e| e.enabled)
                    .map(|e| &e.action)
                {
                    Some(Intent::HostFilterSolo(host)) => {
                        s.perform(Intent::HostFilterToggle(*host), tx)
                    }
                    Some(Intent::SidebarFilter(
                        filter @ (Filter::ShowIdleActivity | Filter::ShowIdleTabs),
                    )) => filter.apply(s),
                    _ => return true,
                }
                tx.instant();
            }
        }
        _ => return false,
    }
    true
}

/// Escape in the find bar while a right-click menu is open. A menu the pointer opened leaves
/// the keyboard where it was, and the find bar is the one field that can have it then: every
/// other field is in a panel, which a menu replaces. The menu is on top, so it closes first and
/// the find bar keeps its query and the keyboard; the next Escape closes the find bar (#375).
/// Held, the key's repeats close nothing more.
fn escape_context_menu(s: &mut Workspace, ev: &KeyEvent, tx: &Tx) -> bool {
    if ev.key != Key::Escape || !s.panel.as_ref().is_some_and(|p| p.is_context_menu()) {
        return false;
    }
    let identity = Input {
        repeat: false,
        ..Input::from_tx(ev, tx)
    }
    .identity();
    s.bindings.consumed.insert(identity, true);
    s.cancel_panel_quiet();
    true
}

/// Keys a terminal's search field takes: Enter selects the next older match and Shift+Enter
/// the next newer one; Escape closes an open right-click menu first, then the search.
pub fn search_key(s: &mut Workspace, key: &(HostId, String), ev: &KeyEvent, tx: &mut Tx) -> bool {
    s.clear_focus_history_walk();
    s.last_keypress = Some(std::time::Instant::now());
    if global_key(s, ev, tx) {
        return true;
    }
    if escape_context_menu(s, ev, tx) {
        return true;
    }
    match ev.key {
        Key::Escape => {
            if s.copy_mode_on(key) {
                let identity = Input {
                    repeat: false,
                    ..Input::from_tx(ev, tx)
                }
                .identity();
                s.bindings.consumed.insert(identity, true);
                s.cancel_copy_mode_search(key, tx);
            } else {
                s.close_search(key, tx);
            }
        }
        Key::Enter => {
            if s.copy_mode_on(key) {
                let identity = Input {
                    repeat: false,
                    ..Input::from_tx(ev, tx)
                }
                .identity();
                s.bindings.consumed.insert(identity, true);
                s.confirm_copy_mode_search(key, tx);
            } else if let Some(term) = s.terminals.get_mut(key) {
                term.send(Command::SearchStep(!ev.mods.shift));
            }
        }
        _ => return false,
    }
    true
}

/// Keys the switcher row being renamed takes: Enter saves, Esc goes back to browsing.
pub fn rename_key(s: &mut Workspace, ev: &KeyEvent, tx: &mut Tx) -> bool {
    match ev.key {
        Key::Enter => s.finish_rename(true),
        Key::Escape => s.finish_rename(false),
        Key::Tab | Key::Up | Key::Down => {}
        _ => return global_key(s, ev, tx),
    }
    true
}

pub const TERMINAL_FOCUS: &str = "window";

/// Leave a key passed by the terminal focus handler to the system, not a second dispatch.
pub fn on_window_key(s: &mut Workspace, ev: &KeyEvent, tx: &mut Tx) -> bool {
    tx.focused() != Some(TERMINAL_FOCUS) && on_key(s, ev, tx)
}

pub fn on_physical_input(s: &mut Workspace, event: &rune::PhysicalInput, _: &mut Tx) -> bool {
    use rune::PhysicalInput;
    match event {
        PhysicalInput::Key {
            key,
            mods,
            pressed,
            consumed_mods,
            ..
        } => {
            use rune::PhysicalKeyCode as Code;
            match key {
                Code::AltLeft => s.held_option.left = *pressed,
                Code::AltRight => s.held_option.right = *pressed,
                _ if !mods.alt => s.held_option = Default::default(),
                _ => {}
            }
            // Rune compares against the unmodified key. Shift+Alt that types "B"
            // instead of "b" can therefore report Alt as consumed even on the Alt side.
            s.composed_option =
                (*pressed && consumed_mods.alt && s.option_composes()).then_some(*key);
        }
        PhysicalInput::FocusLost => {
            s.held_option = Default::default();
            s.composed_option = None;
        }
        PhysicalInput::Modifiers(mods) if !mods.alt => s.held_option = Default::default(),
        PhysicalInput::Modifiers(_) => {}
    }
    false
}

pub(super) fn cancel_drag_escape(s: &mut Workspace, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.key != Key::Escape {
        return false;
    }
    if s.slot_drag.is_some() {
        s.cancel_slot_drag();
        tx.instant();
    } else if s.rearrange.gesture.is_some() {
        s.cancel_rearrange();
    } else {
        return false;
    }
    tx.cancel_pointer();
    true
}

/// The keys that switch the keyboard's layout. They change what the keyboard types, and are
/// no shortcut's or terminal's key.
fn layout_switch_key(key: &Key) -> bool {
    matches!(key, Key::ModeChange | Key::GroupNext)
}

/// Caps Lock and Num Lock. No shortcut, recorder or field takes them, but a terminal does,
/// as themselves (`forward_lock_key`): a program that asked for every key with the kitty
/// keyboard protocol hears them, and Ghostty encodes nothing for them otherwise.
fn lock_key(key: &Key) -> bool {
    matches!(key, Key::CapsLock | Key::NumLock)
}

/// Caps Lock, Num Lock and the keys that switch the keyboard's layout. Rune reports them as
/// keys of their own; they change what the keyboard types, and are no shortcut's key.
pub(super) fn keyboard_state_key(key: &Key) -> bool {
    lock_key(key) || layout_switch_key(key)
}

/// Whether the window's server keymap holds an exclusive mode open, where no unbound key
/// reaches the terminal.
fn in_exclusive_mode(s: &Workspace) -> bool {
    let modes = s.keymap_for(s.active).modes();
    s.bindings
        .modes
        .iter()
        .any(|(name, _)| modes.iter().any(|m| m.name == *name && m.exclusive))
}

/// Whether a lock key may reach the focused terminal now: only from the bare main view, so
/// it ends, cancels or blurs nothing. A recorder, popup, drag, unnamed chord, pending
/// sequence, tab or pane switch, exclusive mode, copy mode or focused field keeps it here.
fn lock_key_reaches_terminal(s: &Workspace, tx: &Tx) -> bool {
    s.recording().is_none()
        && s.panel.is_none()
        && !awaiting_terminal(s)
        && s.drag.is_none()
        && s.layer_drag.is_none()
        && s.slot_drag.is_none()
        && s.rearrange.gesture.is_none()
        && !unnamed_chord(tx)
        && s.bindings.sequence.depth == 0
        && !in_exclusive_mode(s)
        && !s.in_copy_mode()
        && tx.focused().is_none_or(|key| key == TERMINAL_FOCUS)
}

/// What a key's press sent to a terminal, kept until its release.
pub struct Forwarded {
    /// Option composed the press.
    pub composed: bool,
    /// Only the pane that took the press may receive repeats and the release.
    pub(super) pane: (HostId, String),
    /// Keep a lock key's logical name even if the layout switched mid-hold.
    lock: Option<Key>,
}

/// Send a Caps Lock or Num Lock press or repeat to the focused live terminal, named after
/// what the key does (`caps:swapescape` makes Escape's key Caps Lock). Unlike `forward` it
/// leaves the selection, copy mode, the focus history walk, the prompt idle clock and the
/// pause remote navigation waits for (`Workspace::typed_into_terminal`) alone: switching a
/// lock is not typing. A repeat goes only where its press went.
fn forward_lock_key(s: &mut Workspace, ev: &KeyEvent, tx: &Tx) -> bool {
    let code = tx.physical_key();
    let base = tx.key_base();
    let repeat = tx.key_repeat();
    let identity = Input {
        repeat: false,
        ..Input::from_tx(ev, tx)
    }
    .identity();
    let Some(target) = s.input_key() else {
        return false;
    };
    if repeat
        && !s
            .forwarded
            .get(&identity)
            .is_some_and(|held| held.lock.as_ref() == Some(&ev.key) && held.pane == target)
    {
        return false;
    }
    if !lock_key_reaches_terminal(s, tx) {
        return false;
    }
    let action = if repeat {
        Action::Repeat
    } else {
        Action::Press
    };
    let Some(payload) = keys::payload(ev, code, base, action) else {
        return false;
    };
    let Some(term) = s
        .terminals
        .get_mut(&target)
        .filter(|term| term.status().live)
    else {
        return false;
    };
    if term.try_send(Command::Key(payload)) && !repeat {
        s.forwarded.insert(
            identity,
            Forwarded {
                composed: false,
                pane: target,
                lock: Some(ev.key.clone()),
            },
        );
    }
    true
}

/// A key held with Hyper, or with a Meta the keyboard's layout keeps apart from Alt and
/// Super (XKB layouts only). Rune leaves both out of `Mods`, so Hyper+K arrives as a bare K.
/// Rex has no name for such a chord: it is not the bare key's shortcut and not its text.
pub(super) fn unnamed_chord(tx: &Tx) -> bool {
    let held = tx.key_modifier_state();
    held.hyper() || held.xkb_meta()
}

/// Take a key of an [`unnamed_chord`]: no shortcut matches it and no terminal gets it. Its
/// repeats and release stay here too, even once the modifier is let go. A key whose press
/// was forwarded before the modifier went down keeps its release (`on_key_up`).
fn take_unnamed_chord(s: &mut Workspace, ev: &KeyEvent, tx: &Tx) -> bool {
    if !tx.key_repeat() {
        let identity = Input {
            repeat: false,
            ..Input::from_tx(ev, tx)
        }
        .identity();
        s.bindings.consumed.insert(identity, true);
    }
    true
}

pub fn on_key(s: &mut Workspace, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if layout_switch_key(&ev.key) {
        return false;
    }
    if lock_key(&ev.key) {
        return forward_lock_key(s, ev, tx);
    }
    if cancel_drag_escape(s, ev, tx) {
        return true;
    }
    if s.recording().is_some() {
        return super::recorder::key(s, ev, tx);
    }
    if ev.key == Key::Escape && s.layer_drag.is_some() {
        s.cancel_layer_drag();
        return true;
    }
    // Before popups, shortcuts, copy mode and the terminal: none of them is given a bare key
    // that was not pressed bare.
    if unnamed_chord(tx) {
        return take_unnamed_chord(s, ev, tx);
    }
    use super::platform::keys::{WindowMenuKey, window_menu_key};
    let window_key = window_menu_key(&ev.key, ev.mods);
    if let Some(panel) = &s.panel {
        if matches!(panel.kind, PanelKind::Prompt(_)) {
            return s.prompt_key(ev, tx) || popup_key(s, ev, tx);
        }
        if matches!(panel.kind, PanelKind::InstallSsh { .. })
            && ev.key == Key::Enter
            && ev.mods == rune::Mods::default()
        {
            s.install_enter(tx);
            return true;
        }
        // The system's Close would fall through to the window and quit Rex: with a popup
        // or Settings open, Command+W closes that instead.
        if window_key == Some(WindowMenuKey::Close) {
            s.cancel_panel(tx);
            return true;
        }
        if panel.is_list() && tx.focused().is_none() {
            return list_key(s, ev, tx);
        }
        if popup_key(s, ev, tx) {
            return true;
        }
        if ev.key == Key::Escape && tx.focused().is_none() {
            s.cancel_panel(tx);
            return true;
        }
        return false;
    }
    if s.page.takes_keys() && super::page::key(s, ev, tx) {
        return true;
    }
    if s.question_card.is_open() && !s.types_in_answer_stack() {
        super::question_card::key(s, ev, tx);
        return true;
    }
    if s.overlay.is_some() {
        s.last_keypress = Some(std::time::Instant::now());
        if overlay_key(s, ev, tx, window_key) {
            return true;
        }
        if window_key.is_some() {
            return false;
        }
        if !s.answer_stack_takes_keys(tx) {
            consume_key(s, ev, tx);
            return true;
        }
        return forward(s, ev, tx, Vec::new(), false);
    }
    // The main view consumes both shortcuts (including sequence prefixes) and PTY keys.
    s.last_keypress = Some(std::time::Instant::now());
    if ev.key == Key::Escape && s.escape_voice_note() {
        consume_key(s, ev, tx);
        return true;
    }
    if ev.key == Key::Escape
        && ev.mods == rune::Mods::default()
        && !tx.key_repeat()
        && s.escape_undoes_close(std::time::Instant::now())
    {
        consume_key(s, ev, tx);
        s.undo_last_close(tx);
        return true;
    }
    // Dispatch can clear a sequence hint or leave a mode even on a key the PTY gets.
    let plain = s.bindings.sequence.depth == 0 && s.bindings.modes.is_empty();
    if dispatch(s, ev, tx, false) {
        return true;
    }
    // Unbound, these are the window's: Minimize, and Close if its shortcut was taken away.
    // Left untaken, the system's window menu acts on them instead of the program.
    if window_key.is_some() {
        return false;
    }
    if s.in_copy_mode() {
        return s.copy_mode_key(ev, tx);
    }
    forward(s, ev, tx, Vec::new(), plain)
}

fn forward(
    s: &mut Workspace,
    ev: &KeyEvent,
    tx: &mut Tx,
    prefix: Vec<String>,
    plain: bool,
) -> bool {
    let code = tx.physical_key();
    let repeat = tx.key_repeat();
    let base = tx.key_base();
    let identity = Input {
        repeat: false,
        ..Input::from_tx(ev, tx)
    }
    .identity();
    let action = if repeat {
        Action::Repeat
    } else {
        Action::Press
    };
    let bare_modifier = matches!(
        code,
        Some(
            Code::ShiftLeft
                | Code::ShiftRight
                | Code::ControlLeft
                | Code::ControlRight
                | Code::AltLeft
                | Code::AltRight
                | Code::SuperLeft
                | Code::SuperRight
        )
    );
    if s.awaiting_pane() {
        s.bindings.consumed.insert(identity, true);
        if !bare_modifier && keys::payload(ev, code, base, action).is_some() {
            s.input_waits_for_pane();
        }
        return true;
    }
    if switching(s) {
        consume_key(s, ev, tx);
        return true;
    }
    let Some(pane) = s.focused_key() else {
        return true;
    };
    // A key held across a view change or a popup closing cannot start typing elsewhere.
    if repeat
        && !s
            .forwarded
            .get(&identity)
            .is_some_and(|held| held.lock.is_none() && held.pane == pane)
    {
        return true;
    }
    let blur = tx.focused().is_some_and(|key| key != TERMINAL_FOCUS);
    if blur {
        // Both unbound keys and explicit forward bindings return focus to the terminal.
        tx.blur();
    }
    let composes = s.option_choice
        && tx.focused() == Some(TERMINAL_FOCUS)
        && code.is_some()
        && s.composed_option.take() == code
        && keys::is_option_text(ev);
    let payload = keys::payload(ev, code, base, action);
    if payload.is_some() {
        s.clear_focus_history_walk();
        if s.panel.is_none()
            && s.overlay.is_some()
            && s.active_terminal().is_some_and(|t| t.status().live)
        {
            s.claim_overlay_terminal();
        }
    }
    let Some(term) = s.terminals.get_mut(&pane) else {
        return true;
    };
    if !term.status().live {
        return true;
    }
    let only_input = plain
        && !blur
        && term.selection.is_none()
        && !term.selecting
        // Typing starts a blinking cursor's cycle again, which the next poll draws.
        && !s.cursor_blink.running()
        && s.settings.terminal.local_echo == rex_rune::settings::terminal::LocalEcho::Off;
    term.clear_selection();
    if let Some(mut payload) = payload {
        if composes {
            keys::option_composed(&mut payload);
        }
        let accepted = term.try_send(if prefix.is_empty() {
            Command::Key(payload)
        } else {
            Command::KeyWithPrefix {
                key: payload,
                prefix,
            }
        });
        s.last_keypress = Some(std::time::Instant::now());
        if accepted {
            // The terminal worker wakes the view when output actually arrives.
            if only_input && term.notice.is_none() {
                tx.live_only();
            }
            s.typed_into_terminal();
        }
        if accepted && !repeat {
            let held = Forwarded {
                composed: composes,
                pane,
                lock: None,
            };
            s.forwarded.insert(identity, held);
        }
    }
    true
}

/// A release reaches the PTY only when its press did: keys a shortcut, popup or field took
/// keep their releases local, even when the popup closed in between. A release is not typing
/// of its own (`Workspace::typed_into_terminal`): its press already was.
pub fn on_key_up(s: &mut Workspace, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let code = tx.physical_key();
    let base = tx.key_base();
    let identity = Input {
        repeat: false,
        ..Input::from_tx(ev, tx)
    }
    .identity();
    let held = s.forwarded.remove(&identity);
    let consumed = s.bindings.consumed.remove(&identity).is_some();
    if s.is_prompt_open() || s.session_inspector_open() {
        return true;
    }
    let Some(held) = held else {
        return consumed || s.in_copy_mode() || s.panel.is_none() && !keyboard_state_key(&ev.key);
    };
    // A held lock key keeps the name it was pressed under across a layout change.
    let key = match held.lock {
        Some(key) => KeyEvent { key, mods: ev.mods },
        None if keyboard_state_key(&ev.key) => return true,
        None => ev.clone(),
    };
    if let Some(term) = s.terminals.get_mut(&held.pane)
        && term.status().live
        && let Some(mut payload) = keys::payload(&key, code, base, Action::Release)
    {
        if held.composed {
            keys::option_composed(&mut payload);
        }
        if term.try_send(Command::Key(payload)) {
            tx.live_only();
        }
    }
    true
}

pub fn on_ime(s: &mut Workspace, ime: &Ime, tx: &mut Tx) -> bool {
    // A shortcut being recorded takes no composed text, and none of it reaches a terminal.
    if super::recorder::ime(s, ime) || s.panel.is_some() {
        // Text inputs handle their own IME first. A modal's unhandled commit (including
        // composition cancelled by the recorder) must never become terminal paste.
        return true;
    }
    if s.page.is_shown() || s.question_card.is_open() && !s.types_in_answer_stack() {
        return true;
    }
    if matches!(ime, Ime::Commit(text) if !text.is_empty()) && !s.answer_stack_takes_keys(tx) {
        return true;
    }
    if s.awaiting_pane() {
        match ime {
            Ime::Disabled => {
                if let Some(term) = s.active_terminal_mut() {
                    term.preedit.clear();
                }
            }
            Ime::Commit(text) if !text.is_empty() => {
                s.input_waits_for_pane();
            }
            _ => {}
        }
        return true;
    }
    if awaiting_terminal(s) && matches!(ime, Ime::Commit(_) | Ime::Preedit(..)) {
        if matches!(ime, Ime::Commit(text) if !text.is_empty()) {
            switching(s);
        }
        return true;
    }
    if s.overlay.is_none() && s.in_copy_mode() {
        if let Some(term) = s.active_terminal_mut() {
            term.preedit.clear();
        }
        return true;
    }
    if let Ime::Commit(text) = ime
        && !text.is_empty()
        && s.overlay.is_some()
        && s.active_terminal().is_some_and(|t| t.status().live)
    {
        s.claim_overlay_terminal();
    }
    let Some(term) = s.input_terminal_mut() else {
        return false;
    };
    if matches!(ime, Ime::Preedit(..) | Ime::Commit(_) | Ime::Disabled) {
        term.clear_local_echo();
    }
    match ime {
        Ime::Preedit(text, ..) => {
            term.preedit = text.clone();
            if !text.is_empty() {
                s.clear_focus_history_walk();
            }
        }
        Ime::Commit(text) => {
            term.preedit.clear();
            if term.status().live && !text.is_empty() {
                let accepted = term.try_send(Command::Paste(text.clone()));
                s.clear_focus_history_walk();
                s.last_keypress = Some(std::time::Instant::now());
                if accepted {
                    s.typed_into_terminal();
                }
            }
        }
        Ime::Disabled => term.preedit.clear(),
        Ime::Enabled | Ime::Select(_) => {}
    }
    true
}

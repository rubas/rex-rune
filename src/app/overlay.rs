//! Centered live interactive terminal overlays: Answer Stack and Quick-Work Preview.
//!
//! State lives on `Workspace.overlay`, separate from `Workspace.panel`, so live PTY key
//! forwarding, IME composition, and bare `Escape` keep flowing to the overlay terminal
//! without touching workspace slots or `HostModel::selected`.
mod question;

use super::{
    activity::{agent_name, blocks, pane_activity, waiting_block},
    keycaps, machine_icons,
    navigation::Visit,
    notify::NoteTarget,
    term::{self, CursorLook, GridLook, MouseGesture},
    terminal_search::PendingFind,
    terminals::short_elapsed,
    terminals::{Section, Terminal},
    theme::*,
    widgets::glyph,
    workspace::{HostId, Workspace},
};
use rex_rune::{
    connection::{HostCommand, HostModel, OwnMode, VisibleWindow, activity::ProgramState},
    keymap::command_key,
    ports::HostLocality,
    terminal::selection::Phase as SelectionPhase,
};
use rexrs::api::session;
use rune::{
    Color, Cursor, El, Phase, PointerButton, PointerEvent, Tx, WheelEvent, col, el, row, text,
};
use std::time::Instant;

pub const ANSWER_STACK_TOGGLE: &str = "client.answer_stack.toggle";
pub const ANSWER_STACK_NEXT: &str = "client.answer_stack.next";
pub const ANSWER_STACK_PREV: &str = "client.answer_stack.prev";
pub const ANSWER_STACK_JUMP: &str = "client.answer_stack.jump";
pub const QUICK_PREVIEW_TOGGLE: &str = "client.quick_preview.toggle";

const ANSWER_STACK_SIZE: [f32; 2] = [920., 940.];
const QUICK_PREVIEW_SIZE: [f32; 2] = [882., 820.];
const VIEWPORT_MARGIN: f32 = 48.;
const HEADER_HEIGHT: f32 = 40.;
const STRIP_HEIGHT: f32 = 34.;
const STRIP_GAP: f32 = 4.;
const FOOTNOTE_HEIGHT: f32 = 22.;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub host: HostId,
    pub session: String,
    pub window: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mode {
    AnswerStack { cards: Vec<Target>, cursor: usize },
    QuickPreview { target: Target },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TerminalOverlay {
    pub mode: Mode,
    /// Answer Stack: the pane of the front card that waits. The card shows it and types into it
    /// for as long as it waits, so a question from another pane of the tab never takes the typing.
    pub waiting: Option<String>,
    /// Host that currently holds `HostCommand::OverlayWindow(Some(...))`.
    pub streaming_host: Option<HostId>,
    /// Target currently requested via `HostCommand::OverlayWindow(Some(...))`.
    pub streaming_target: Option<Target>,
    /// True once the person clicked, typed, or committed IME text into this card.
    pub claimed: bool,
    /// Next 60-second elapsed-age redraw deadline while this overlay stays open.
    pub activity_refresh: Option<Instant>,
}

impl TerminalOverlay {
    fn front_target(&self) -> Option<&Target> {
        match &self.mode {
            Mode::AnswerStack { cards, cursor } => cards.get(*cursor),
            Mode::QuickPreview { target } => Some(target),
        }
    }
}

impl Workspace {
    pub fn is_answer_stack_open(&self) -> bool {
        matches!(
            self.overlay.as_ref().map(|o| &o.mode),
            Some(Mode::AnswerStack { .. })
        )
    }

    pub fn is_quick_preview_open(&self) -> bool {
        matches!(
            self.overlay.as_ref().map(|o| &o.mode),
            Some(Mode::QuickPreview { .. })
        )
    }

    pub fn overlay_target(&self) -> Option<Target> {
        self.overlay.as_ref()?.front_target().cloned()
    }

    fn front_tab(&self) -> Option<(&HostModel, &session::Window)> {
        self.tab_of(self.overlay.as_ref()?.front_target()?)
    }

    fn tab_of(&self, target: &Target) -> Option<(&HostModel, &session::Window)> {
        let model = &self.hosts[self.host_index(target.host)?].model;
        let window = model.window_in(&target.session, Some(&target.window))?;
        Some((model, window))
    }

    /// The pane that waits in Answer Stack's front card: the one it shows while that still
    /// waits, else the one its card opens on.
    fn front_waiting_block(&self) -> Option<String> {
        if !self.is_answer_stack_open() {
            return None;
        }
        let (model, window) = self.front_tab()?;
        let shown = self.overlay.as_ref()?.waiting.as_deref();
        blocks(window)
            .find(|block| {
                shown == Some(*block) && pane_activity(model, block).state == ProgramState::Blocked
            })
            .map(str::to_owned)
            .or_else(|| self.first_waiting_block(self.overlay.as_ref()?.front_target()?))
    }

    /// The pane an Answer Stack card opens on: one that only its terminal can answer, as the
    /// question card has the others, else the one whose question the tab's row shows.
    fn first_waiting_block(&self, target: &Target) -> Option<String> {
        let host = self.host_index(target.host)?;
        let (model, window) = self.tab_of(target)?;
        let (_, other) = self.asked_in(host, &target.session, &target.window);
        other.or_else(|| waiting_block(model, window))
    }

    /// The name of the agent whose pane an Answer Stack card shows, or would open on. Its tab can
    /// go by another agent.
    fn card_agent(&self, target: &Target) -> Option<String> {
        if !self.is_answer_stack_open() {
            return None;
        }
        let front = self.overlay.as_ref()?.front_target();
        let block = if front == Some(target) {
            self.overlay_focused_block()?.1
        } else {
            self.first_waiting_block(target)?
        };
        let (model, window) = self.tab_of(target)?;
        let generated = self.generated_titles();
        agent_name(model, &target.session, window, &block, generated)
    }

    /// The `(HostId, block_id)` of the pane the active overlay card shows, when live: in Answer
    /// Stack the one that waits, in Quick Preview the tab's focused one.
    pub fn overlay_focused_block(&self) -> Option<(HostId, String)> {
        let (_, window) = self.front_tab()?;
        let overlay = self.overlay.as_ref()?;
        let block = overlay
            .waiting
            .as_ref()
            .or(window.focused_block_id.as_ref())?;
        Some((overlay.front_target()?.host, block.clone()))
    }

    fn waiting_targets(&self) -> Vec<Target> {
        self.terminals_by_state(Instant::now())
            .into_iter()
            .flat_map(|(_, rows)| rows)
            .filter(|l| l.terminal.waiting())
            .map(|l| Target {
                host: self.hosts[l.host].id,
                session: l.terminal.session,
                window: l.terminal.window,
            })
            .collect()
    }

    fn default_quick_preview_target(&self) -> Option<Target> {
        let listed = self.terminals_by_state(Instant::now());
        let offscreen = |preferred: Section| {
            listed
                .iter()
                .filter(|(section, _)| *section == preferred)
                .flat_map(|(_, rows)| rows)
                .find(|l| !self.tab_in_front(l.host, &l.terminal.session, &l.terminal.window))
                .map(|l| Target {
                    host: self.hosts[l.host].id,
                    session: l.terminal.session.clone(),
                    window: l.terminal.window.clone(),
                })
        };
        offscreen(Section::Ready)
            .or_else(|| offscreen(Section::Running))
            .or_else(|| offscreen(Section::NeedsYou))
            .or_else(|| {
                let row = self.row_on_screen()?;
                Some(Target {
                    host: row.host,
                    session: row.session,
                    window: row.window,
                })
            })
    }

    fn prepare_overlay(&mut self, tx: &mut Tx) {
        self.clear_focus_history_walk();
        self.cancel_slot_drag();
        self.cancel_layer_drag();
        self.cancel_rearrange();
        self.drag = None;
        if tx
            .focused()
            .is_some_and(|key| key != super::input::TERMINAL_FOCUS)
        {
            tx.blur();
        }
        if self.option_choice && self.panel.is_none() {
            tx.focus(super::input::TERMINAL_FOCUS, false);
        }
    }

    fn overlay_blocked_by_modal(&self) -> bool {
        self.is_prompt_open() || self.recording().is_some()
    }

    fn install_overlay(&mut self, mode: Mode, tx: &mut Tx) {
        if self.overlay_blocked_by_modal() {
            return;
        }
        if self.panel.is_some() {
            self.close_panel(tx);
            if self.overlay_blocked_by_modal() {
                return;
            }
        }
        self.prepare_overlay(tx);
        let (streaming_host, streaming_target) = self
            .overlay
            .as_ref()
            .map(|o| (o.streaming_host, o.streaming_target.clone()))
            .unwrap_or((None, None));
        self.overlay = Some(TerminalOverlay {
            mode,
            waiting: None,
            streaming_host,
            streaming_target,
            claimed: false,
            activity_refresh: None,
        });
        self.sync_overlay_stream();
    }

    /// The toolbar's activity chip opens Answer stack while an agent waits, and the Activity
    /// list otherwise.
    pub(super) fn press_activity_chip(&mut self, needs_you: bool, tx: &mut Tx) {
        if needs_you {
            self.open_answer_stack(tx);
        } else {
            self.show_activity_elsewhere();
        }
    }

    pub(super) fn activity_chip_shortcut(&self, needs_you: bool) -> String {
        if needs_you {
            self.shortcut_help("Answer waiting", ANSWER_STACK_TOGGLE)
        } else {
            self.shortcut_help("Show activity", super::activity_list::ACTION)
        }
    }

    /// Open Answer Stack on the ordered `NeedsYou` queue. Does nothing if none await or if a
    /// `rex.ui` prompt or shortcut recorder owns the window.
    pub fn open_answer_stack(&mut self, tx: &mut Tx) {
        if self.overlay_blocked_by_modal() {
            return;
        }
        if self.open_question(tx) {
            return;
        }
        let cards = self.waiting_targets();
        if cards.is_empty() {
            if self.is_answer_stack_open() {
                self.close_overlay(tx);
            } else {
                self.inform("No terminals waiting for an answer.");
            }
            return;
        }
        self.install_overlay(Mode::AnswerStack { cards, cursor: 0 }, tx);
    }

    pub fn toggle_answer_stack(&mut self, tx: &mut Tx) {
        if self.overlay_blocked_by_modal() {
            return;
        }
        if self.go_on_from_question(tx) {
            return;
        }
        if self.is_answer_stack_open() {
            self.close_overlay(tx);
        } else {
            self.open_answer_stack(tx);
        }
    }

    /// Open Quick Preview for a specific `(host, session, window)` without touching slots or
    /// `HostModel::selected`. Does nothing if a `rex.ui` prompt or shortcut recorder is open.
    pub fn open_quick_preview(&mut self, target: Target, tx: &mut Tx) {
        if self.overlay_blocked_by_modal() {
            return;
        }
        let Some(host) = self.host_index(target.host) else {
            return;
        };
        if !self.hosts[host].model.connected
            || self.hosts[host]
                .model
                .window_in(&target.session, Some(&target.window))
                .is_none()
        {
            return;
        }
        self.install_overlay(Mode::QuickPreview { target }, tx);
    }

    pub fn toggle_quick_preview(&mut self, tx: &mut Tx) {
        if self.is_quick_preview_open() {
            self.close_overlay(tx);
        } else if let Some(target) = self.default_quick_preview_target() {
            self.open_quick_preview(target, tx);
        } else {
            self.inform("No terminal available to preview.");
        }
    }

    pub fn close_overlay(&mut self, tx: &mut Tx) {
        let shown = self.overlay_focused_block();
        let Some(overlay) = self.overlay.take() else {
            return;
        };
        if let Some(host_id) = overlay.streaming_host
            && let Some(host) = self.host_index(host_id)
        {
            self.send(host, HostCommand::OverlayWindow(None));
        }
        self.restore_pane_rects();
        if overlay.claimed
            && let Some(shown) = shown
        {
            self.claimed.remove(&shown);
        }
        self.claim_visible();
        if self.option_choice && self.panel.is_none() {
            tx.focus(super::input::TERMINAL_FOCUS, false);
        }
    }

    /// Promote the front overlay target into the main workspace (focused slot in workspace
    /// mode, or server view navigation otherwise) and dismiss the overlay. A pane that waits
    /// takes the focus there, as after `next_waiting`.
    pub fn promote_overlay(&mut self, tx: &mut Tx) {
        let Some(target) = self.overlay_target() else {
            return;
        };
        let waiting = self.overlay.as_ref().and_then(|o| o.waiting.clone());
        self.close_overlay(tx);
        let tab = NoteTarget {
            host: target.host,
            session: target.session.clone(),
            window: Some(target.window.clone()),
        };
        let visit = Visit {
            host: target.host,
            session: target.session,
            window: Some(target.window),
        };
        if self.slots.in_workspace() {
            self.choose_slot(self.slots.focused, visit, tx);
        } else {
            self.observe_navigation();
            self.navigate_to(visit, tx);
        }
        if let Some(block) = waiting {
            self.pending_find = Some(PendingFind::new(tab, block, None));
        }
    }

    pub fn answer_stack_step(&mut self, delta: isize) {
        let Some(TerminalOverlay {
            mode: Mode::AnswerStack { cards, cursor },
            ..
        }) = &mut self.overlay
        else {
            return;
        };
        if cards.len() <= 1 {
            return;
        }
        *cursor = (*cursor as isize + delta).rem_euclid(cards.len() as isize) as usize;
        self.sync_overlay_stream();
    }

    pub fn answer_stack_jump(&mut self, index: usize) {
        let Some(TerminalOverlay {
            mode: Mode::AnswerStack { cards, cursor },
            ..
        }) = &mut self.overlay
        else {
            return;
        };
        let next = index.saturating_sub(1);
        if next < cards.len() && *cursor != next {
            *cursor = next;
            self.sync_overlay_stream();
        }
    }

    /// Claim size ownership once for the front overlay card when the user interacts with it.
    pub fn claim_overlay_terminal(&mut self) {
        if self.overlay.as_ref().is_none_or(|o| o.claimed) {
            return;
        }
        let Some(target) = self.overlay_target() else {
            return;
        };
        let Some(host) = self.host_index(target.host) else {
            return;
        };
        let Some((_, block)) = self.overlay_focused_block() else {
            return;
        };
        if let Some(overlay) = &mut self.overlay {
            overlay.claimed = true;
        }
        self.send(
            host,
            HostCommand::Claim {
                session: target.session,
                blocks: vec![block],
                mode: OwnMode::Request,
            },
        );
    }

    /// Keep the front card on the pane that waits, and `OverlayWindow` streaming its tab, and
    /// clear the previous host if the target moved across hosts.
    fn sync_overlay_stream(&mut self) {
        let Some(next_target) = self.overlay_target() else {
            return;
        };
        let waiting = self.front_waiting_block();
        if let Some(overlay) = &mut self.overlay
            && (overlay.waiting != waiting
                || overlay.streaming_target.as_ref() != Some(&next_target))
        {
            overlay.waiting = waiting;
            overlay.claimed = false;
        }
        let prev_host = self.overlay.as_ref().and_then(|o| o.streaming_host);
        let prev_target = self
            .overlay
            .as_ref()
            .and_then(|o| o.streaming_target.clone());
        if prev_target.as_ref() == Some(&next_target) {
            return;
        }
        if let Some(old_host) = prev_host
            && old_host != next_target.host
            && let Some(idx) = self.host_index(old_host)
        {
            self.send(idx, HostCommand::OverlayWindow(None));
        }
        let Some(next_idx) = self.host_index(next_target.host) else {
            return;
        };
        self.send(
            next_idx,
            HostCommand::OverlayWindow(Some(VisibleWindow {
                session: next_target.session.clone(),
                window: Some(next_target.window.clone()),
            })),
        );
        if let Some(overlay) = &mut self.overlay {
            overlay.streaming_host = Some(next_target.host);
            overlay.streaming_target = Some(next_target);
        }
    }

    /// Reconcile an open overlay on host wake: auto-advance when the front card leaves
    /// `NeedsYou`, or auto-dismiss when 0 waiting cards remain / QuickPreview disappears.
    pub(super) fn sync_overlay(&mut self, tx: &mut Tx) {
        let Some(overlay) = self.overlay.as_ref() else {
            return;
        };
        match &overlay.mode {
            Mode::QuickPreview { target } => {
                let alive = self.host_index(target.host).is_some_and(|h| {
                    let m = &self.hosts[h].model;
                    m.connected && m.window_in(&target.session, Some(&target.window)).is_some()
                });
                if !alive {
                    self.close_overlay(tx);
                } else {
                    self.sync_overlay_stream();
                }
            }
            Mode::AnswerStack { cards, cursor } => {
                let old_cards = cards.clone();
                let old_cursor = *cursor;
                let fresh = self.waiting_targets();
                if fresh.is_empty() {
                    self.close_overlay(tx);
                    return;
                }
                let old_front = old_cards.get(old_cursor);
                let next_cursor = if let Some(front) = old_front
                    && let Some(pos) = fresh.iter().position(|t| t == front)
                {
                    pos
                } else {
                    old_cards
                        .get(old_cursor + 1..)
                        .into_iter()
                        .flatten()
                        .find_map(|after| fresh.iter().position(|t| t == after))
                        .unwrap_or(0)
                };
                if let Some(TerminalOverlay {
                    mode: Mode::AnswerStack { cards, cursor },
                    ..
                }) = &mut self.overlay
                {
                    *cards = fresh;
                    *cursor = next_cursor;
                }
                self.sync_overlay_stream();
            }
        }
    }
}

/// Overlay layer mounted above workspace/toolbars and below `Workspace.panel` dialogs.
pub(crate) fn view(s: &Workspace, viewport: [f32; 2], px: f32) -> Option<El> {
    let overlay = s.overlay.as_ref()?;
    let now = Instant::now();
    let scrim = el()
        .key("overlay-scrim")
        .pin(Some(0.), Some(0.), Some(0.), Some(0.))
        .fill(Color::BLACK.alpha(if palette().dark { 0.56 } else { 0.34 }))
        .preserve_focus_on_press(true)
        .on_press(|s: &mut Workspace, tx: &mut Tx| s.close_overlay(tx))
        .on_secondary_press(|s: &mut Workspace, _, tx: &mut Tx| s.close_overlay(tx))
        .on_wheel(|_: &mut Workspace, _, _| true);

    let content = match &overlay.mode {
        Mode::AnswerStack { cards, cursor } => {
            answer_stack_view(s, cards, *cursor, viewport, px, now)
        }
        Mode::QuickPreview { target } => quick_preview_view(s, target, viewport, px, now),
    };

    Some(
        el().key("terminal-overlay")
            .pin(Some(0.), Some(0.), Some(0.), Some(0.))
            .center()
            .child(scrim)
            .child(content),
    )
}

fn answer_stack_view(
    s: &Workspace,
    cards: &[Target],
    cursor: usize,
    viewport: [f32; 2],
    px: f32,
    now: Instant,
) -> El {
    let peeking_count = cards.len().saturating_sub(1).min(2);
    let strips_h = if peeking_count > 0 {
        peeking_count as f32 * (STRIP_HEIGHT + STRIP_GAP)
    } else {
        0.
    };
    let foot_h = FOOTNOTE_HEIGHT + 8.;
    let max_w = (viewport[0] - VIEWPORT_MARGIN).max(320.);
    let max_h = (viewport[1] - VIEWPORT_MARGIN).max(260.);
    let modal_w = ANSWER_STACK_SIZE[0].min(max_w);
    let total_h = ANSWER_STACK_SIZE[1].min(max_h);
    let front_h = (total_h - strips_h - foot_h).max(160.);

    let front = cards.get(cursor);
    let front_card = match front {
        Some(target) => modal_card(
            s,
            "answer-stack-card",
            target,
            [modal_w, front_h],
            rgb(accent()),
            px,
            now,
            true,
            cards.len() > 1,
        ),
        None => el(),
    };

    let mut stack = col()
        .key("answer-stack")
        .w(modal_w)
        .center()
        .child(front_card);

    for offset in 1..=peeking_count {
        let idx = (cursor + offset) % cards.len();
        let width_ratio = if offset == 1 { 0.96 } else { 0.92 };
        let strip_w = (modal_w * width_ratio).round();
        stack = stack.child(peeking_strip(s, &cards[idx], idx, offset, strip_w, now));
    }

    stack.child(footnote())
}

fn quick_preview_view(
    s: &Workspace,
    target: &Target,
    viewport: [f32; 2],
    px: f32,
    now: Instant,
) -> El {
    let max_w = (viewport[0] - VIEWPORT_MARGIN).max(320.);
    let max_h = (viewport[1] - VIEWPORT_MARGIN).max(260.);
    let modal_w = QUICK_PREVIEW_SIZE[0].min(max_w);
    let foot_h = FOOTNOTE_HEIGHT + 8.;
    let modal_h = QUICK_PREVIEW_SIZE[1].min(max_h - foot_h).max(160.);

    col()
        .key("quick-preview")
        .w(modal_w)
        .center()
        .child(modal_card(
            s,
            "quick-preview-card",
            target,
            [modal_w, modal_h],
            border_strong(),
            px,
            now,
            false,
            false,
        ))
        .child(footnote())
}

#[allow(clippy::too_many_arguments)]
fn modal_card(
    s: &Workspace,
    key: &str,
    target: &Target,
    size: [f32; 2],
    rim: Color,
    px: f32,
    now: Instant,
    answer_stack: bool,
    can_skip: bool,
) -> El {
    let meta = card_meta(s, target, now);
    let header = card_header(s, &meta, answer_stack, can_skip);
    let body = terminal_body(s, target, px, size[0]);

    let inner = col()
        .w_full()
        .h_full()
        .clip_rounded(14.)
        .child(header)
        .child(el().w_full().h(1.).fill(border_subtle()))
        .child(body);

    el().key(key.to_owned())
        .role("dialog")
        .label(meta.title)
        .size(size[0], size[1])
        .fill(rgb(popover()).alpha(if palette().dark { 0.97 } else { 0.99 }))
        .backdrop_blur(22.)
        .border(1., rim)
        .radius(14.)
        .continuous_corners()
        .box_shadow(shadow(0., 18., 44., drop_shadow(0.55)))
        .preserve_focus_on_press(true)
        .on_press(|_: &mut Workspace| {})
        .child(inner)
}

struct CardMeta {
    title: String,
    machine_icon: Option<&'static rune::Icon>,
    machine_label: String,
    state_label: String,
    state_tone: u32,
}

fn card_meta(s: &Workspace, target: &Target, now: Instant) -> CardMeta {
    let Some(host_idx) = s.host_index(target.host) else {
        return CardMeta {
            title: "Terminal".into(),
            machine_icon: None,
            machine_label: String::new(),
            state_label: String::new(),
            state_tone: muted_on_popover(),
        };
    };
    let config = &s.settings.hosts[host_idx];
    let remote = HostLocality::from_endpoint(&config.endpoint) != HostLocality::Local;
    let machine_icon = remote.then(|| machine_icons::icon(config.icon.as_deref()));
    let term_info = find_terminal(s, host_idx, &target.session, &target.window, now);

    let (title, state_word, age_text, state_tone) = match term_info {
        Some(t) => {
            let word = t
                .word
                .as_ref()
                .map(|(w, tone)| (w.to_string(), *tone))
                .unwrap_or_else(|| ("Ready".to_owned(), muted_on_popover()));
            let age = t.age.map(|a| short_elapsed(a, now));
            let name = s.card_agent(target).unwrap_or(t.name);
            (name, word.0, age, word.1)
        }
        None => (
            "Terminal".to_owned(),
            String::new(),
            None,
            muted_on_popover(),
        ),
    };

    let state_label = match (state_word.is_empty(), age_text) {
        (false, Some(age)) => format!("{state_word} · {age}"),
        (false, None) => state_word,
        (true, Some(age)) => age,
        (true, None) => String::new(),
    };

    CardMeta {
        title,
        machine_icon,
        machine_label: config.label.clone(),
        state_label,
        state_tone,
    }
}

fn find_terminal(
    s: &Workspace,
    host_idx: usize,
    session: &str,
    window: &str,
    now: Instant,
) -> Option<Terminal> {
    s.terminals(host_idx, now)
        .into_iter()
        .find(|t| t.session == session && t.window == window)
}

fn card_header(s: &Workspace, meta: &CardMeta, answer_stack: bool, can_skip: bool) -> El {
    let cmd = command_key();
    let dock_cap = if cmd { "⌘ ↵" } else { "Ctrl ↵" };
    let skip_cap = keycaps::spell(&s.shortcut_chords(ANSWER_STACK_NEXT, &serde_json::Value::Null));
    let close_cap = if cmd { "⇧ Esc" } else { "Shift Esc" };
    let dock_label = if answer_stack {
        "Dock"
    } else {
        "Open in workspace"
    };

    let mut left = row().gap(8.).center_y().grow(1.).shrink().min_w(0.).child(
        text(meta.title.clone())
            .font(medium(13.5))
            .color(rgb(ink()))
            .truncate()
            .shrink(),
    );
    if let Some(icon) = meta.machine_icon {
        left = left.child(
            glyph(icon, 13., rgb(muted_on_popover()))
                .help(meta.machine_label.clone())
                .inert(),
        );
    }
    if !meta.state_label.is_empty() {
        left = left.child(
            text(meta.state_label.clone())
                .font(ui(11.5))
                .color(rgb(meta.state_tone))
                .shrink(),
        );
    }

    let mut actions = row().gap(6.).center_y();
    actions = actions.child(header_button(
        "overlay-dock",
        dock_label,
        Some(dock_cap),
        true,
        true,
        |s: &mut Workspace, tx: &mut Tx| s.promote_overlay(tx),
    ));
    if answer_stack {
        actions = actions.child(header_button(
            "overlay-skip",
            "Skip",
            (!skip_cap.is_empty()).then_some(skip_cap.as_str()),
            false,
            can_skip,
            |s: &mut Workspace, _: &mut Tx| s.answer_stack_step(1),
        ));
    }
    actions = actions.child(header_button(
        "overlay-close",
        "Close",
        Some(close_cap),
        false,
        true,
        |s: &mut Workspace, tx: &mut Tx| s.close_overlay(tx),
    ));

    let _ = s;
    row()
        .key("overlay-header")
        .w_full()
        .h(HEADER_HEIGHT)
        .px(14.)
        .gap(12.)
        .center_y()
        .child(left)
        .child(actions)
}

fn header_button(
    key: &str,
    label: &str,
    shortcut: Option<&str>,
    primary: bool,
    enabled: bool,
    on_press: impl Fn(&mut Workspace, &mut Tx) + 'static,
) -> El {
    let mut btn = row()
        .key(key.to_owned())
        .role("button")
        .label(label.to_owned())
        .h(26.)
        .px(9.)
        .gap(6.)
        .center_y()
        .radius(7.)
        .continuous_corners()
        .preserve_focus_on_press(true);

    if primary {
        btn = btn
            .fill(rgb(accent()).alpha(0.14))
            .border(1., rgb(accent()).alpha(0.36));
    } else {
        btn = btn.fill(tint(0.06)).border(1., border_subtle());
    }

    if enabled {
        btn = btn
            .cursor(Cursor::Pointer)
            .hover_fill(if primary {
                rgb(accent()).alpha(0.22)
            } else {
                tint(0.11)
            })
            .press_fill(tint(0.15))
            .on_press(on_press);
    } else {
        btn = btn.disabled(true).opacity(0.38);
    }

    let btn = btn.child(text(label.to_owned()).font(medium(11.5)).color(rgb(ink())));
    match shortcut {
        Some(shortcut) => btn.child(compact_cap(shortcut)),
        None => btn,
    }
}

fn compact_cap(label: &str) -> El {
    el().h(17.)
        .min_w(17.)
        .px(4.)
        .center()
        .radius(4.)
        .continuous_corners()
        .fill(tint(0.07))
        .border(1., tint(0.08))
        .child(
            text(label.to_owned())
                .font(medium(10.))
                .color(rgb(muted_on_popover())),
        )
}

fn peeking_strip(
    s: &Workspace,
    target: &Target,
    card_index: usize,
    strip_offset: usize,
    width: f32,
    now: Instant,
) -> El {
    let meta = card_meta(s, target, now);
    let cap_label = (card_index < 3)
        .then(|| {
            keycaps::spell(&s.shortcut_chords(
                ANSWER_STACK_JUMP,
                &serde_json::json!({"index": card_index + 1}),
            ))
        })
        .filter(|s| !s.is_empty());

    let mut strip = row()
        .key(format!("overlay-peek-{strip_offset}"))
        .role("button")
        .label(format!("Jump to {}", meta.title))
        .w(width)
        .h(STRIP_HEIGHT)
        .mt(STRIP_GAP)
        .px(14.)
        .gap(8.)
        .center_y()
        .fill(rgb(popover()).alpha(if palette().dark {
            0.91 - 0.06 * (strip_offset - 1) as f32
        } else {
            0.96
        }))
        .border(1., border_strong())
        .radius(10.)
        .continuous_corners()
        .cursor(Cursor::Pointer)
        .hover_fill(tint(0.08))
        .press_fill(tint(0.12))
        .preserve_focus_on_press(true)
        .on_press(move |s: &mut Workspace| s.answer_stack_jump(card_index + 1));

    if let Some(cap) = cap_label {
        strip = strip.child(compact_cap(&cap));
    }
    strip = strip.child(
        text(meta.title)
            .font(medium(12.))
            .color(rgb(ink()))
            .truncate()
            .shrink()
            .grow(1.)
            .min_w(0.),
    );
    if let Some(icon) = meta.machine_icon {
        strip = strip.child(
            glyph(icon, 13., rgb(muted_on_popover()))
                .help(meta.machine_label)
                .inert(),
        );
    }
    if !meta.state_label.is_empty() {
        strip = strip.child(
            text(meta.state_label)
                .font(ui(11.5))
                .color(rgb(meta.state_tone)),
        );
    }
    strip
}

fn footnote() -> El {
    let words = if command_key() {
        "Bare Esc goes to the terminal · ⇧ Esc closes"
    } else {
        "Bare Esc goes to the terminal · Shift Esc closes"
    };
    el().key("overlay-footnote")
        .h(FOOTNOTE_HEIGHT)
        .mt(8.)
        .px(10.)
        .center()
        .radius(6.)
        .fill(Color::BLACK.alpha(if palette().dark { 0.35 } else { 0.55 }))
        .child(text(words).font(ui(11.)).color(Color::WHITE.alpha(0.78)))
}

fn terminal_body(s: &Workspace, target: &Target, px: f32, card_width: f32) -> El {
    let Some(host_idx) = s.host_index(target.host) else {
        return empty_body("Waiting for host…");
    };
    let model = &s.hosts[host_idx].model;
    let Some((_, block)) = s.overlay_focused_block() else {
        return empty_body(if model.connected {
            "Opening terminal…"
        } else {
            "Waiting for host…"
        });
    };
    if let Some(note) = super::block_panes::note(model, &block, f32::INFINITY) {
        return note;
    }
    let key = (target.host, block.clone());
    let Some(t) = s.terminals.get(&key) else {
        return empty_body(if model.connected {
            "Opening terminal…"
        } else {
            "Waiting for host…"
        });
    };

    let colors = s.term_colors();
    let fill = t.body(&colors);
    let m = term::Metrics { px, ..s.metrics() };
    let look = GridLook {
        cursor: Some(if s.window_focused {
            CursorLook::Block
        } else {
            CursorLook::Hollow
        }),
        cursor_force: s
            .settings
            .terminal
            .cursor_force
            .then(|| s.settings.terminal.cursor_style.shape()),
        blink_off: s.window_focused && s.cursor_blink.hides(&key),
        ime: Some(s.terminal_option_as_alt()),
        colors,
    };

    let (k1, k2, k3, k4, k5) = (
        key.clone(),
        key.clone(),
        key.clone(),
        key.clone(),
        key.clone(),
    );
    let (pad_x, pad_y) = s.settings.padding();
    // As in a pane, Max width narrows the cells and the margins still take the pointer.
    let (left, width) = t.column((card_width - 2. * pad_x).max(0.), m.cell.0);
    let mut grid = el()
        .key(format!("overlay-grid:{block}"))
        .pin(Some(0.), Some(0.), Some(0.), Some(0.))
        .cursor(if t.link.is_some() {
            Cursor::Pointer
        } else if t.tracking() {
            Cursor::Default
        } else {
            Cursor::Text
        })
        .instant_changes()
        .motion(STILL);
    if t.tracking() || s.primary_selection() {
        grid = grid.pointer_buttons([PointerButton::Middle]);
    }
    grid = grid
        .on_layout_tx(move |s: &mut Workspace, r, tx| {
            let cell = s.metrics().cell;
            let visible_focused = s.window_focused;
            let Some(t) = s.terminals.get_mut(&k1) else {
                return;
            };
            let old_grid = ((t.rect[2] / cell.0).floor(), t.visible_rows(cell));
            t.rect = r;
            t.resize_if_owner(cell, visible_focused);
            let same_grid = old_grid == ((r[2] / cell.0).floor(), t.visible_rows(cell));
            if same_grid {
                tx.live_only();
            }
        })
        .on_drag(move |s: &mut Workspace, d, tx| {
            let mut d = *d;
            d.x -= left;
            if d.phase == Phase::Down {
                if tx
                    .focused()
                    .is_some_and(|f| f != super::input::TERMINAL_FOCUS)
                {
                    tx.blur();
                }
                if s.option_choice && s.panel.is_none() {
                    tx.focus(super::input::TERMINAL_FOCUS, false);
                }
                s.claim_overlay_terminal();
            }
            let cell = s.metrics().cell;
            let copies = s.settings.terminal.copy_on_selection || s.primary_selection();
            let button = match tx.button() {
                PointerButton::Primary => "left",
                PointerButton::Middle => "middle",
                _ => return,
            };
            let mods = tx.mods();
            let primary = super::platform::keys::primary(mods);
            let options = s.link_options(k2.0, primary);
            let Some(t) = s.terminals.get_mut(&k2) else {
                return;
            };
            let at = t.cell_at(d.x, d.y, cell);
            if d.phase == Phase::Down {
                t.primary_press = (button == "middle" && !t.tracking()).then_some((d.x, d.y));
                t.pressed_link = None;
                if button == "left"
                    && primary
                    && let Some((_, link)) = t.link_at(d.x, d.y, cell, options)
                {
                    t.clear_selection();
                    t.mouse = None;
                    t.pressed_link = Some(link);
                    return;
                }
                if t.tracking() && !mods.shift && t.status().live {
                    t.clear_selection();
                    t.mouse = Some(MouseGesture { button });
                    t.send_mouse("press", Some(button), at, mods);
                    return;
                }
                t.mouse = None;
            }
            if let Some(pressed) = &t.pressed_link {
                if d.phase != Phase::Up {
                    tx.live_only();
                    return;
                }
                let same = t
                    .link_at(d.x, d.y, cell, options)
                    .is_some_and(|(_, l)| &l == pressed);
                if let Some(link) = t.pressed_link.take().filter(|_| same) {
                    s.activate_link(&k2, link.target);
                }
                return;
            }
            if let Some(gesture) = t.mouse {
                match d.phase {
                    Phase::Move => {
                        tx.live_only();
                        if t.mouse_cell != Some(at) {
                            t.send_mouse("motion", Some(gesture.button), at, mods);
                        }
                    }
                    Phase::Up => {
                        t.mouse = None;
                        t.send_mouse("release", Some(gesture.button), at, mods);
                    }
                    _ => {}
                }
                return;
            }
            if button != "left" {
                if let Some((x, y)) = t.primary_press
                    && (d.x - x).hypot(d.y - y) > 3.
                {
                    t.primary_press = None;
                }
                if d.phase == Phase::Up && t.primary_press.take().is_some() && !t.tracking() {
                    s.paste_primary(&k2.1);
                }
                return;
            }
            if d.phase != Phase::Down && !t.selecting {
                return;
            }
            let i = t.index(d.x, d.y, cell);
            let phase = match d.phase {
                Phase::Down => {
                    t.begin_selection(i, d.clicks);
                    SelectionPhase::Down(d.clicks)
                }
                Phase::Move => {
                    t.extend_selection(i);
                    SelectionPhase::Move
                }
                Phase::Up => SelectionPhase::Up,
            };
            t.selection_event(phase, d.x, d.y, cell);
            if copies && d.phase == Phase::Up {
                t.want_selected_text();
            }
        })
        .on_pointer_move_local(move |s: &mut Workspace, p: PointerEvent, tx: &mut Tx| {
            let cell = s.metrics().cell;
            let primary = super::platform::keys::primary(tx.mods());
            let options = s.link_options(k3.0, primary);
            let Some(t) = s.terminals.get_mut(&k3) else {
                tx.live_only();
                return;
            };
            if t.selecting {
                tx.live_only();
                return;
            }
            let link = if primary {
                t.link_at(p.x - left, p.y, cell, options)
            } else {
                None
            };
            let same = link.as_ref().map(|(_, l)| l) == t.link.as_ref().map(|(_, l)| l);
            t.link = link;
            if same {
                tx.live_only();
            }
            let at = t.cell_at(p.x - left, p.y, cell);
            if tx.mods().shift || t.mouse.is_some() || !t.tracking() || !t.status().live {
                return;
            }
            if t.mouse_cell != Some(at) {
                t.send_mouse("motion", None, at, tx.mods());
            }
        })
        .on_hover_change(move |s: &mut Workspace, inside: bool, _: &mut Tx| {
            if !inside && let Some(t) = s.terminals.get_mut(&k4) {
                t.link = None;
            }
        })
        .on_wheel(move |s: &mut Workspace, e: WheelEvent, tx| {
            let scale = if e.precise { s.ui_scale() } else { 1. };
            let cell = s.metrics().cell;
            let multiplier = s.settings.terminal.scroll_multiplier();
            let lines = {
                let Some(t) = s.terminals.get_mut(&k5) else {
                    return false;
                };
                t.wheel_lines(
                    &e,
                    cell.1,
                    scale,
                    multiplier,
                    false,
                    &mut s.last_ticked_wheel,
                )
            };
            let mut visible = false;
            if lines != 0.
                && let Some(t) = s.terminals.get_mut(&k5)
            {
                let at = t.cell_at(e.x - left, e.y, cell);
                let notice = t.notice.clone();
                t.scroll_wheel(at, lines as i32, e.mods.shift);
                visible = t.notice != notice;
            }
            if !visible {
                tx.live_only();
            }
            true
        })
        .child(
            el().pin(Some(left), Some(0.), None, Some(0.))
                .w(width)
                .instant_changes()
                .motion(STILL)
                .child(term::grid(&format!("overlay-g:{block}"), t, &m, look)),
        );

    col()
        .w_full()
        .grow(1.)
        .min_h(0.)
        .px(pad_x)
        .py(pad_y)
        .fill(rgb(fill))
        .instant_changes()
        .motion(STILL)
        .child(el().grow(1.).w_full().min_h(0.).child(grid))
}

fn empty_body(message: &str) -> El {
    col()
        .w_full()
        .grow(1.)
        .min_h(0.)
        .center()
        .fill(rgb(card()))
        .instant_changes()
        .motion(STILL)
        .child(text(message.to_owned()).font(ui(13.)).color(rgb(muted())))
}

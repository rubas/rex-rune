//! Centered live interactive terminal overlays: Answer Stack and Quick-Work Preview.
//!
//! State lives on `Workspace.overlay`, separate from `Workspace.panel`, so live PTY key
//! forwarding, IME composition, and bare `Escape` keep flowing to the overlay terminal
//! without touching workspace slots or `HostModel::selected`.
pub(super) mod look;
mod round;
mod round_view;

use super::{
    machine_icons,
    navigation::Visit,
    notify::NoteTarget,
    question_card::{Place, World},
    term::{self, CursorLook, GridLook, MouseGesture},
    terminal_search::PendingFind,
    terminals::short_elapsed,
    terminals::{Section, Terminal},
    theme::*,
    widgets::glyph,
    workspace::{HostId, Workspace},
};
use rex_rune::{
    connection::{HostCommand, HostModel, OverlayWindows, OwnMode, VisibleWindow},
    keymap::command_key,
    ports::HostLocality,
    terminal::selection::Phase as SelectionPhase,
};
use rexrs::api::session;
use round::Round;
use rune::{
    Color, Cursor, El, Phase, PointerButton, PointerEvent, Tx, WheelEvent, col, el, row, text,
};
use std::time::Instant;

pub const ANSWER_STACK_TOGGLE: &str = "client.answer_stack.toggle";
pub const ANSWER_STACK_NEXT: &str = "client.answer_stack.next";
pub const ANSWER_STACK_PREV: &str = "client.answer_stack.prev";
pub const ANSWER_STACK_JUMP: &str = "client.answer_stack.jump";
pub const QUICK_PREVIEW_TOGGLE: &str = "client.quick_preview.toggle";

const QUICK_PREVIEW_SIZE: [f32; 2] = [882., 820.];
const VIEWPORT_MARGIN: f32 = 48.;
const HEADER_HEIGHT: f32 = 40.;
const FOOTNOTE_HEIGHT: f32 = 22.;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub host: HostId,
    pub session: String,
    pub window: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Mode {
    AnswerStack(Round),
    QuickPreview { target: Target },
}

#[derive(Clone, Debug, PartialEq)]
pub struct TerminalOverlay {
    pub mode: Mode,
    /// True once the person clicked, typed, or committed IME text into this card.
    pub claimed: bool,
    /// Next 60-second elapsed-age redraw deadline while this overlay stays open.
    pub activity_refresh: Option<Instant>,
}

impl TerminalOverlay {
    fn target(&self) -> Target {
        match &self.mode {
            Mode::AnswerStack(round) => round.target(),
            Mode::QuickPreview { target } => target.clone(),
        }
    }
}

impl Workspace {
    pub fn is_answer_stack_open(&self) -> bool {
        matches!(
            self.overlay.as_ref().map(|o| &o.mode),
            Some(Mode::AnswerStack(_))
        )
    }

    pub fn is_quick_preview_open(&self) -> bool {
        matches!(
            self.overlay.as_ref().map(|o| &o.mode),
            Some(Mode::QuickPreview { .. })
        )
    }

    pub fn overlay_target(&self) -> Option<Target> {
        self.overlay.as_ref().map(TerminalOverlay::target)
    }

    fn tab_of(&self, target: &Target) -> Option<(&HostModel, &session::Window)> {
        let model = &self.hosts[self.host_index(target.host)?].model;
        let window = model.window_in(&target.session, Some(&target.window))?;
        Some((model, window))
    }

    /// The `(HostId, block_id)` of the pane the open overlay shows: in Answer Stack the one that
    /// waits, in Quick Preview the tab's focused one while that is live.
    pub fn overlay_focused_block(&self) -> Option<(HostId, String)> {
        if let Some(round) = self.round() {
            // Also when it just closed: a key for it must not reach the terminal behind.
            let pane = round.front();
            return Some((pane.host, pane.block.clone()));
        }
        let target = self.overlay_target()?;
        let (_, window) = self.tab_of(&target)?;
        Some((target.host, window.focused_block_id.clone()?))
    }

    fn default_quick_preview_target(&self) -> Option<Target> {
        let listed = self.terminals_by_state(Instant::now());
        let offscreen = |preferred: Section| {
            listed
                .iter()
                .filter(|(section, _)| *section == preferred)
                .flat_map(|(_, rows)| rows)
                // What was read, never ran or only watches is no reason to look.
                .filter(|l| {
                    let new = l.terminal.section == Section::Ready && !l.terminal.read;
                    preferred != Section::Ready || new
                })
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

    /// Ends drags and leaves text fields.
    pub(super) fn prepare_overlay(&mut self, tx: &mut Tx) {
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

    pub(super) fn overlay_blocked_by_modal(&self) -> bool {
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
        self.overlay = Some(TerminalOverlay {
            mode,
            claimed: false,
            activity_refresh: None,
        });
    }

    /// The toolbar's activity chip opens Answer stack while an agent waits, and the Activity
    /// list otherwise.
    pub(super) fn press_activity_chip(&mut self, needs_you: bool, tx: &mut Tx) {
        if needs_you {
            self.usage_log.action("needs_you.chip", "pointer");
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
        if self.is_answer_stack_open() {
            self.close_overlay(tx);
        }
        self.install_overlay(Mode::QuickPreview { target }, tx);
        self.prepare_next(tx);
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
        self.log_question();
        let Some(overlay) = self.overlay.take() else {
            return;
        };
        self.put_question_away(tx);
        self.leave_page();
        self.prepare_next(tx);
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
        let waiting = self.round().map(|round| round.front().block.clone());
        self.leaves_by("tab");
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

    /// Claim size ownership once for the front overlay card when the user interacts with it.
    /// Answer Stack leaves a pane the size its own tab gave it.
    pub fn claim_overlay_terminal(&mut self) {
        if self.is_answer_stack_open() {
            self.type_in_answer_stack(true);
            return;
        }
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
        let listed = self.hosts[host].model.block(&block);
        if !listed.is_none_or(rex_rune::connection::blocks::takes_calls) {
            return;
        }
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

    /// Gets the pane that Answer Stack goes to next ready before he gets there.
    pub(super) fn prepare_next(&mut self, tx: &mut Tx) {
        let now = Instant::now();
        let world = self.questions(now);
        self.prepare_next_of(&world, now, tx);
    }

    fn prepare_next_of(&mut self, world: &World, now: Instant, tx: &mut Tx) {
        let next = self.next_waiting_place(world, now);
        self.sync_overlay_stream(next.as_ref());
        self.look_ahead(world, next.as_ref(), now, tx);
        self.keep_pictures(world, next.as_ref());
    }

    /// Has each host stream the tab that the overlay shows and the one Answer Stack goes to next,
    /// so a pane is drawn the moment he gets to it. While Answer Stack is closed that is the one
    /// it would open with. A session he hasn't joined waits until he opens Answer Stack.
    fn sync_overlay_stream(&mut self, next: Option<&Place>) {
        let shown = self.overlay_target();
        let mut next = next.map(|place| place.tab());
        if self.round().is_none() {
            next.take_if(|next| {
                let host = self.host_index(next.host);
                !host.is_some_and(|h| self.hosts[h].model.attached.contains(&next.session))
            });
        }
        for host in 0..self.hosts.len() {
            let id = self.hosts[host].id;
            let here = |tab: &Option<Target>| {
                let tab = tab.as_ref().filter(|tab| tab.host == id)?;
                Some(VisibleWindow {
                    session: tab.session.clone(),
                    window: Some(tab.window.clone()),
                })
            };
            let windows = OverlayWindows {
                shown: here(&shown),
                next: here(&next),
            };
            let asked = self.overlay_windows.entry(id).or_default();
            if *asked != windows {
                asked.clone_from(&windows);
                self.send(host, HostCommand::OverlayWindows(windows));
            }
        }
    }

    /// On a host's wake: Answer Stack follows its round, and Quick Preview
    /// closes with its tab.
    pub(super) fn sync_overlay(&mut self, tx: &mut Tx) {
        match self.overlay.as_ref().map(|overlay| &overlay.mode) {
            None => self.prepare_next(tx),
            Some(Mode::QuickPreview { target }) => {
                let alive = self.host_index(target.host).is_some_and(|h| {
                    let m = &self.hosts[h].model;
                    m.connected && m.window_in(&target.session, Some(&target.window)).is_some()
                });
                if !alive {
                    self.close_overlay(tx);
                } else {
                    self.prepare_next(tx);
                }
            }
            Some(Mode::AnswerStack(_)) => {
                self.sync_round(tx);
            }
        }
    }
}

/// Where a notice stands while Answer Stack or a page is open, so that it covers neither the
/// question nor the way out.
pub(super) fn notice_corner(s: &Workspace, viewport: [f32; 2]) -> Option<[f32; 2]> {
    let framed = s.is_answer_stack_open() || s.page.is_shown();
    framed.then(|| look::Frame::of(viewport).corner(viewport))
}

/// Overlay layer mounted above workspace/toolbars and below `Workspace.panel` dialogs.
pub(crate) fn view(s: &Workspace, viewport: [f32; 2], px: f32) -> Option<El> {
    let overlay = s.overlay.as_ref()?;
    let now = Instant::now();
    let content = match &overlay.mode {
        Mode::AnswerStack(round) => round_view::view(s, round, viewport, px),
        Mode::QuickPreview { target } => quick_preview_view(s, target, viewport, px, now),
    };

    Some(look::over("overlay", Workspace::close_overlay, content))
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
) -> El {
    let meta = card_meta(s, target, now);
    let header = card_header(&meta);
    let body = terminal_body(s, target, px, size[0], None);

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
            (t.name, word.0, age, word.1)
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

fn card_header(meta: &CardMeta) -> El {
    let cmd = command_key();
    let dock_cap = if cmd { "⌘ ↵" } else { "Ctrl ↵" };
    let close_cap = if cmd { "⇧ Esc" } else { "Shift Esc" };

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
        "Open in workspace",
        dock_cap,
        true,
        |s: &mut Workspace, tx: &mut Tx| s.promote_overlay(tx),
    ));
    actions = actions.child(header_button(
        "overlay-close",
        "Close",
        close_cap,
        false,
        |s: &mut Workspace, tx: &mut Tx| s.close_overlay(tx),
    ));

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
    shortcut: &str,
    primary: bool,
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

    btn.cursor(Cursor::Pointer)
        .hover_fill(if primary {
            rgb(accent()).alpha(0.22)
        } else {
            tint(0.11)
        })
        .press_fill(tint(0.15))
        .on_press(on_press)
        .child(text(label.to_owned()).font(medium(11.5)).color(rgb(ink())))
        .child(compact_cap(shortcut))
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

/// The live terminal. Answer Stack gives it its `sides` and draws it at the size its own tab gave it.
fn terminal_body(
    s: &Workspace,
    target: &Target,
    px: f32,
    card_width: f32,
    sides: Option<[f32; 2]>,
) -> El {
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
    let answering = sides.is_some();
    let ([left_side, right_side], [above, below]) = match sides {
        Some(sides) => (sides, round_view::PADDING),
        None => {
            let (x, y) = s.settings.padding();
            ([x, x], [y, y])
        }
    };
    let room = (card_width - left_side - right_side).max(0.);
    let m = if answering {
        round_view::fitted(s, t, room)
    } else {
        s.metrics()
    };
    let m = term::Metrics { px, ..m };
    let typing = s.window_focused && (!answering || s.types_in_answer_stack());
    let look = GridLook {
        cursor: Some(if typing {
            CursorLook::Block
        } else {
            CursorLook::Hollow
        }),
        cursor_force: s
            .settings
            .terminal
            .cursor_force
            .then(|| s.settings.terminal.cursor_style.shape()),
        blink_off: typing && s.cursor_blink.hides(&key),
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
    // As in a pane, Max width narrows the cells and the margins still take the pointer.
    let (left, width) = if answering {
        (0., room)
    } else {
        t.column(room, m.cell.0)
    };
    let mut grid = el().key(format!("overlay-grid:{block}"));
    grid = if answering {
        round_view::place_grid(grid, t, m.cell.1)
    } else {
        grid.pin(Some(0.), Some(0.), Some(0.), Some(0.))
    };
    grid = grid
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
            if s.is_answer_stack_open() {
                if s.show_at_own_size(&k1, r) {
                    tx.live_only();
                }
                return;
            }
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
                if !s.answer_stack_takes_keys(tx) {
                    return;
                }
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
            let cell = s.overlay_cell(&k2);
            let copies = s.settings.terminal.copy_on_selection || s.primary_selection();
            let button = match tx.button() {
                PointerButton::Primary => "left",
                PointerButton::Middle => "middle",
                _ => return,
            };
            let mods = tx.mods();
            let primary = super::platform::keys::primary(mods);
            let options = s.link_options(k2.0, primary);
            let shift_pastes = s.shift_middle_click_paste();
            let Some(t) = s.terminals.get_mut(&k2) else {
                return;
            };
            let at = t.cell_at(d.x, d.y, cell);
            if d.phase == Phase::Down {
                t.press_primary(button, mods.shift && shift_pastes, (d.x, d.y));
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
                if let Some(over_tracking) = t.release_primary(&d) {
                    s.paste_primary(&k2.1, over_tracking);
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
            let cell = s.overlay_cell(&k3);
            let primary = super::platform::keys::primary(tx.mods());
            let options = s.link_options(k3.0, primary);
            let machine = s.link_machine(k3.0);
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
            t.link_options = options;
            t.link_machine = machine;
            if same {
                tx.live_only();
            }
            let at = t.cell_at(p.x - left, p.y, cell);
            if tx.mods().shift
                || t.mouse.is_some()
                || t.primary_press.is_some()
                || !t.tracking()
                || !t.status().live
            {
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
            let cell = s.overlay_cell(&k5);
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

    let grid_box = el().grow(1.).w_full().min_h(0.);
    let grid_box = if answering {
        round_view::whole_rows(s, grid_box, grid, m.cell.1)
    } else {
        grid_box.child(grid)
    };
    col()
        .w_full()
        .grow(1.)
        .min_h(0.)
        .pl(left_side)
        .pr(right_side)
        .pt(above)
        .pb(below)
        .fill(rgb(fill))
        .instant_changes()
        .motion(STILL)
        .child(grid_box)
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

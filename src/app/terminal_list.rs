//! The sidebar's list by state (By state tab position): every terminal of every connected
//! host in sections, Needs you, Idle, Running, Paused, Done and Background, each newest change
//! first and two lines a terminal, then the machines with a count and a plus each. Background
//! holds the terminals of the hosts' background sessions and is folded until the person opens
//! it; one of them that needs the person sits in Needs you, tagged Background. The list orders
//! itself, so its rows are not drag handles. Its find field finds terminals.
use super::{
    activity::tab_programs,
    activity_list::{Presentation, elapsed, short_elapsed},
    matching,
    notify::NoteTarget,
    panel::{Entry, Intent, PanelKind},
    tab_icons,
    tabs::{TabAction, muted_mark, target_ring},
    terminals::{Listed, Section, Terminal, fold_done},
    theme::*,
    widgets::glyph,
    workspace::Workspace,
};
use rex_rune::connection::{HostCommand, activity::TerminalProgress};
use rune::{Cursor, El, PointerButton, Span, Tx, col, el, row, text};
use std::{borrow::Cow, ops::Range, time::Instant};

/// Rows in points: a terminal's two lines sit 17 pt apart, baseline to baseline, and 27.5 pt
/// run from its last baseline to the next title's capitals.
const HEADER_ROW: f32 = 28.;
const TERMINAL_ROW: f32 = 50.;
const TERMINAL_GAP: f32 = 4.;
const MACHINE_ROW: f32 = 28.;
const MACHINE_GAP: f32 = 2.;
const GROUP_GAP: f32 = 12.;
/// Line 1's box, a point taller than its text so both baselines land 17 pt apart.
const LINE_1: f32 = 16.;
/// A program glyph's slot and its gap: line 2 starts on the title's edge.
const SLOT: f32 = 15.;
const SLOT_GAP: f32 = 8.;

fn key(section: Section) -> &'static str {
    match section {
        Section::NeedsYou => "needs-you",
        Section::Idle => "idle",
        Section::Running => "running",
        Section::Paused => "paused",
        Section::Done => "done",
        Section::Background => "background",
    }
}

/// The list, and its height for the sidebar's overflow cues.
pub fn list(s: &Workspace, now: Instant) -> (El, f32) {
    let mut list = col().key("sidebar-content").px(8.);
    let mut height = 0.;
    let mut counts = vec![0; s.hosts.len()];
    for (section, rows) in s.terminals_by_state(now) {
        for listed in &rows {
            counts[listed.host] += 1;
        }
        let header_key = format!("terminal-section-header:{}", key(section));
        let mut group = col()
            .key(format!("terminal-section:{}", key(section)))
            .gap(TERMINAL_GAP)
            .child(if section == Section::Background {
                background_header(header_key, rows.len(), s.background_unfolded)
            } else {
                header(header_key, section.label(), Some(rows.len()))
            });
        height += HEADER_ROW;
        let on_screen =
            |l: &Listed| s.tab_in_front(l.host, &l.terminal.session, &l.terminal.window);
        let (shown, more) = match section {
            Section::Done => {
                let (newest, folded) = fold_done(&rows, on_screen);
                let shown = if s.done_unfolded {
                    rows.iter().collect()
                } else {
                    newest
                };
                (shown, folded > 0)
            }
            // Folded, it keeps only the terminal on screen, so the list never loses it.
            Section::Background if !s.background_unfolded => {
                (rows.iter().filter(|l| on_screen(l)).collect(), false)
            }
            _ => (rows.iter().collect::<Vec<_>>(), false),
        };
        for listed in shown {
            group = group.child(terminal_row(s, listed, section, now));
            height += TERMINAL_GAP + TERMINAL_ROW;
        }
        if more {
            group = group.child(show_more(s.done_unfolded));
            height += TERMINAL_GAP + HEADER_ROW;
        }
        list = list.child(group.pb(GROUP_GAP));
        height += GROUP_GAP;
    }
    let mut machines = col().key("machines").gap(MACHINE_GAP).child(header(
        "machines-header".into(),
        "Machines",
        None,
    ));
    height += HEADER_ROW;
    for (index, count) in counts.into_iter().enumerate() {
        machines = machines.child(machine_row(s, index, count));
        height += MACHINE_GAP + MACHINE_ROW;
    }
    (list.child(machines.pb(GROUP_GAP)), height + GROUP_GAP)
}

/// A section's name in the sidebar's group label style, and how many it holds.
fn header(key: String, label: &str, count: Option<usize>) -> El {
    let header = header_row(key).child(group_label(label).grow(1.).shrink());
    match count {
        Some(count) => header.child(group_count(count)),
        None => header,
    }
}

/// Background's header, a button that folds and unfolds the section: its name with a chevron
/// that says which, and how many terminals it holds.
fn background_header(key: String, count: usize, unfolded: bool) -> El {
    let action = if unfolded {
        "Hide background terminals"
    } else {
        "Show background terminals"
    };
    header_row(key)
        .role("button")
        .label(action)
        .radius(8.)
        .continuous_corners()
        .hover(tint(0.05))
        .cursor(Cursor::Pointer)
        .preserve_focus_on_press(true)
        .on_press_tx(|s: &mut Workspace, tx: &mut Tx| {
            s.background_unfolded = !s.background_unfolded;
            tx.blur();
        })
        .child(
            row()
                .grow(1.)
                .shrink()
                .min_w(0.)
                .center_y()
                // No gap: the glyph's own side bearing sets it 6 pt from the capitals.
                .child(group_label(Section::Background.label()).shrink())
                .child(glyph(
                    if unfolded { &CHEVRON } else { &RIGHT },
                    13.,
                    rgb(muted()),
                )),
        )
        .child(group_count(count))
}

fn header_row(key: String) -> El {
    row()
        .key(key)
        .h(HEADER_ROW)
        // Capitals sit high in a box that keeps room for descenders: this centres them.
        .pt(1.)
        .px(10.)
        .gap(SLOT_GAP)
        .center_y()
}

fn group_label(label: &str) -> El {
    text(label.to_owned())
        .font(label_caps())
        .text_case(rune::TextCase::Uppercase)
        .color(rgb(muted()))
        .truncate()
}

fn group_count(count: usize) -> El {
    text(count.to_string())
        .font(medium(10.5))
        .color(rgb(quiet()))
}

/// A terminal in two lines: its program and name, with the word its tab shows on the right;
/// then its machine and what its program says, with the age on the right. Rows of the
/// sections that wait for the person are bright, the others quiet; the terminal on screen
/// is bright on the selected tab's fill.
fn terminal_row(s: &Workspace, listed: &Listed, section: Section, now: Instant) -> El {
    let Listed { host, terminal: t } = listed;
    let host = *host;
    let model = &s.hosts[host].model;
    let active = s.tab_in_front(host, &t.session, &t.window);
    let lit = active || section.bright();
    let (title, line) = if lit {
        (ink(), muted_on_rail())
    } else {
        (quiet(), quiet())
    };
    let programs = model
        .views
        .get(&t.session)
        .and_then(|v| {
            v.windows
                .iter()
                .find(|w| w.window_id.as_deref() == Some(t.window.as_str()))
        })
        .map(|w| tab_programs(model, w))
        .unwrap_or_default();
    let icons = tab_icons::icons_of(&programs, s.settings.interface.tab_icon_count);
    let id = format!("{host}:{}", t.window);
    let mut first = tab_icons::append_toned(
        row().h(LINE_1).gap(SLOT_GAP).center_y(),
        &format!("terminal-icon:{id}"),
        &icons,
        active,
        s.settings.interface.tab_icon_color,
        if lit { ink() } else { quiet_icon() },
    )
    .child(
        text(t.name.clone())
            .key(format!("terminal-name:{id}"))
            .font(if active { medium(12.5) } else { ui(12.5) })
            .color(rgb(title))
            .truncate()
            .help_when_truncated(t.name.clone())
            .grow(1.)
            .min_w(0.),
    );
    if let Some((word, tone)) = &word_under(section, t) {
        first = first.child(
            text(word.to_string())
                .key(format!("terminal-word:{id}"))
                .font(medium(10.5))
                .color(rgb(*tone)),
        );
    }
    if t.muted {
        first = first.child(muted_mark(&t.window));
    }
    let machine = &s.settings.hosts[host].label;
    let (said, tag) = said(machine, t, section);
    let mut second = row()
        .h(13.)
        .pl(icons.len() as f32 * (SLOT + SLOT_GAP))
        .gap(SLOT_GAP)
        .center_y()
        .child(
            text(said.clone())
                .key(format!("terminal-line2:{id}"))
                .font(ui(11.))
                .color(rgb(line))
                // Quiet only off the row on screen, whose fill quiet text misses 4.5:1 on.
                .spans(
                    tag.filter(|_| !active)
                        .map(|r| Span::new(r.start, r.end).color(rgb(quiet())))
                        .into_iter()
                        .collect::<Vec<_>>(),
                )
                .truncate()
                .help_when_truncated(said)
                .grow(1.)
                .min_w(0.),
        );
    if let Some(age) = t.age {
        // Short, as the corner of an Activity row; its tooltip says, as that row does, when
        // the age is only the last report's and the state may have begun earlier.
        second = second.child(
            text(short_elapsed(age, now))
                .key(format!("terminal-age:{id}"))
                .help(elapsed(age, t.state.timed(), now).label)
                .font(ui(11.))
                .color(rgb(line)),
        );
    }
    let label = [
        Some(t.name.as_str()),
        Some(machine.as_str()),
        t.folder.as_deref(),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" · ");
    let (session, window) = (t.session.clone(), t.window.clone());
    let (rename_session, rename_window) = (session.clone(), window.clone());
    let (menu_session, menu_window) = (session.clone(), window.clone());
    let mut row = col()
        .key(format!("terminal:{host}:{}:{}", t.session, t.window))
        .role("tab")
        .focus_selected(active)
        .label(if t.muted {
            format!("{label} · Muted")
        } else {
            label
        })
        .h(TERMINAL_ROW)
        .px(10.)
        .pt(9.)
        .gap(3.)
        .radius(8.)
        .continuous_corners()
        .cursor(Cursor::Pointer)
        .preserve_focus_on_press(true)
        .pointer_buttons([PointerButton::Middle])
        .on_press_tx(move |s: &mut Workspace, tx: &mut Tx| {
            // Middle-click closes, behind the same confirmation as Close tab.
            if tx.button() == PointerButton::Middle {
                if let Some(target) = s.tab_target(host, &session, &window) {
                    s.perform(Intent::Window(target, TabAction::Close), tx);
                }
            } else {
                s.select_window(host, session.clone(), window.clone(), tx);
                tx.blur();
            }
        })
        .on_double_press_tx(move |s: &mut Workspace, tx: &mut Tx| {
            if let Some(target) = s.tab_target(host, &rename_session, &rename_window) {
                s.perform(Intent::Window(target, TabAction::Rename), tx);
            }
        })
        .on_secondary_press(move |s: &mut Workspace, p, _| {
            s.tab_menu(host, &menu_session, &menu_window, (p.x, p.y))
        })
        .child(first)
        .child(second);
    row = if active {
        row.fill(tint(0.11))
            .border_gradient(1., tint(0.15), tint(0.04))
    } else {
        row.hover(tint(0.05))
    };
    if s.tab_targeted(host, &t.window) {
        row = row.child(target_ring(&t.window, 8.));
    }
    row
}

/// Done's fold: the rest of its terminals, and back to the newest few.
fn show_more(unfolded: bool) -> El {
    let label = if unfolded { "Show less" } else { "Show more" };
    row()
        .key("terminals-show-more")
        .role("button")
        .label(label)
        .h(HEADER_ROW)
        .pl(10. + SLOT + SLOT_GAP)
        .pr(10.)
        .center_y()
        .radius(8.)
        .continuous_corners()
        .hover(tint(0.05))
        .cursor(Cursor::Pointer)
        .preserve_focus_on_press(true)
        .on_press_tx(|s: &mut Workspace, tx: &mut Tx| {
            s.done_unfolded = !s.done_unfolded;
            tx.blur();
        })
        .child(text(label).font(ui(12.)).color(rgb(muted())))
}

/// A machine: its kind and name, how many terminals it has, and a plus for a new session
/// there; Retry in the plus's place while it is offline.
fn machine_row(s: &Workspace, index: usize, count: usize) -> El {
    let config = &s.settings.hosts[index];
    let connected = s.hosts[index].model.connected;
    let (tone, icon_tone) = if connected && count > 0 {
        (muted(), muted())
    } else {
        (quiet(), quiet_icon())
    };
    let mut row = row()
        .key(format!("machine:{index}"))
        .h(MACHINE_ROW)
        .pl(10.)
        // The + lines up under the panel header's +.
        .pr(3.)
        .gap(4.)
        .center_y()
        .radius(8.)
        .on_secondary_press(move |s: &mut Workspace, p, _| s.host_menu(index, (p.x, p.y)))
        .child(
            row()
                .key(format!("machine-label:{index}"))
                .role("button")
                .label(config.label.clone())
                .grow(1.)
                .shrink()
                .h_full()
                .gap(SLOT_GAP)
                .center_y()
                .cursor(Cursor::Pointer)
                .preserve_focus_on_press(true)
                .on_press_tx(move |s: &mut Workspace, tx: &mut Tx| {
                    s.activate_host(index, tx);
                    tx.blur();
                })
                .child(el().size(SLOT, SLOT).center().child(glyph(
                    s.host_icon(index),
                    13.,
                    rgb(icon_tone),
                )))
                // The name's capitals centre on its icon, as a terminal's title does.
                .child(
                    text(config.label.clone())
                        .font(ui(12.5))
                        .color(rgb(tone))
                        .truncate()
                        .pt(2.)
                        .grow(1.)
                        .shrink(),
                ),
        );
    if connected && count > 0 {
        row = row.child(
            text(count.to_string())
                .key(format!("machine-count:{index}"))
                .label(format!(
                    "{count} terminal{}",
                    if count == 1 { "" } else { "s" }
                ))
                .font(medium(10.5))
                .color(rgb(quiet()))
                // On the name's baseline.
                .pt(1.),
        );
    }
    if connected {
        let help = format!("New session on {}", config.label);
        row.child(
            el().key(format!("machine-new-session:{index}"))
                .role("button")
                .label(help.clone())
                .help(help)
                .size(22., 22.)
                .center()
                .radius(6.)
                .hover(tint(0.06))
                .press(tint(0.1))
                .cursor(Cursor::Pointer)
                .preserve_focus_on_press(true)
                .tab_index(-1)
                .on_press_tx(move |s: &mut Workspace, tx: &mut Tx| {
                    s.create_session(index, None, tx);
                    tx.blur();
                })
                .child(glyph(&PLUS, 13., rgb(muted()))),
        )
    } else {
        let status = s.hosts[index].model.status.clone();
        row.child(
            text("Retry")
                .key(format!("retry-host:{index}"))
                .role("button")
                .label(format!("Retry connection to {}", config.label))
                .help(status)
                .font(medium(11.5))
                .color(rgb(accent()))
                .px(6.)
                .cursor(Cursor::Pointer)
                .preserve_focus_on_press(true)
                .on_press_tx(move |s: &mut Workspace, tx: &mut Tx| {
                    s.clear_focus_history_walk();
                    s.send(index, HostCommand::Reconnect);
                    tx.blur();
                }),
        )
    }
}

/// A terminal's second line: its machine; Background, quiet, for a background terminal that
/// sits in another section; then the first line of its program's message, which can run to
/// several lines and whose first says what it is about. Returns the line and its tag's bytes.
fn said(machine: &str, t: &Terminal, section: Section) -> (String, Option<Range<usize>>) {
    let mut line = machine.to_owned();
    let mut tag = None;
    if t.background && section != Section::Background {
        // One quiet unit with the dot before it, so it reads as part of the place.
        let start = line.len();
        line.push_str(" · ");
        line.push_str(Section::Background.label());
        tag = Some(start..line.len());
    }
    if let Some(message) = t.message.as_deref().and_then(|m| m.lines().next()) {
        line.push_str(" · ");
        line.push_str(message);
    }
    (line, tag)
}

/// The word a terminal shows under its section: under Paused, only how far along it got.
fn word_under(section: Section, t: &Terminal) -> Option<(Cow<'static, str>, u32)> {
    match (section, t.progress) {
        (Section::Paused, Some(TerminalProgress::Paused(n))) => {
            n.map(|n| (format!("{n}%").into(), warning()))
        }
        _ => t.word.clone(),
    }
}

impl Workspace {
    /// `session.switch` (Ctrl K): where the sidebar lists terminals by state it finds a
    /// terminal, as the list's find field does; elsewhere it switches session.
    pub fn switch_or_find(&mut self) {
        if self.terminal_list() {
            self.find_terminals();
        } else {
            self.picker(true);
        }
    }

    /// The session button's help: its key only while that key switches session.
    pub fn switch_session_help(&self) -> String {
        if self.terminal_list() {
            "Switch session".into()
        } else {
            self.shortcut_help("Switch session", "session.switch")
        }
    }

    /// The list's find field: every terminal it lists, Done's folded ones too, under the same
    /// sections and in the same order, opening on the terminal on screen.
    pub fn find_terminals(&mut self) {
        self.open_panel(
            PanelKind::Terminals,
            "Find a terminal",
            &[("", "Filter terminals…", "")],
        );
        let on_screen = self.entries().iter().position(|e| match &e.action {
            Intent::ActivityTab(t) => self.host_index(t.host).is_some_and(|host| {
                t.window
                    .as_deref()
                    .is_some_and(|window| self.tab_in_front(host, &t.session, window))
            }),
            _ => false,
        });
        self.select_row(on_screen.unwrap_or(0));
        self.panel.as_mut().unwrap().reveal = true;
    }

    /// The find field's rows, drawn as Activity rows: a terminal matches by its title, its
    /// machine or its program's message.
    pub fn terminal_entries(&self, query: &str) -> Vec<Entry> {
        let now = Instant::now();
        let rows = self
            .terminals_by_state(now)
            .into_iter()
            .flat_map(|(section, rows)| rows.into_iter().map(move |listed| (section, listed)))
            .filter_map(|(section, Listed { host, terminal: t })| {
                let (place, _) = said(&self.settings.hosts[host].label, &t, section);
                let (word, tone) = word_under(section, &t).unzip();
                let id = self.hosts[host].id;
                let mut entry = Entry::new(
                    t.name,
                    word.unwrap_or_default(),
                    section.label(),
                    Intent::ActivityTab(NoteTarget {
                        host: id,
                        session: t.session,
                        window: Some(t.window.clone()),
                    }),
                );
                let key = matching::label_or_fields(query, &mut entry, &place)?;
                entry.id = Some(format!("terminal:{}:{}", id.0, t.window).into());
                entry.activity = Some(Presentation {
                    icon: t.program.icon(),
                    place,
                    tone: tone.unwrap_or_else(muted),
                    elapsed: t.age.map(|age| elapsed(age, t.state.timed(), now)),
                });
                Some((entry, key))
            })
            .collect();
        matching::rank_in_groups(rows)
    }
}

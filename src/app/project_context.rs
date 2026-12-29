//! The selected tab's project, GitHub links and running time. Nothing here
//! reads a checkout or contacts GitHub. The checkout can be on another host.
use super::{
    activity::{tab_activity, tab_facts},
    dialogs::Toasts,
    pane_header, project_icons, prompts,
    terminal_list::close_tab,
    terminals,
    theme::*,
    toolbar::chip_press,
    widgets::glyph,
    workspace::Workspace,
};
use rex_rune::{
    connection::{activity::ProgramState, prompt::PromptIcon},
    settings::interface::ToolbarBehavior,
};
use rune::{El, Icon, Tx, col, el, row, text};
use std::time::Instant;

pub(super) fn enabled(s: &Workspace) -> bool {
    (s.by_state() || s.focus_rail_active())
        && !s.slots.in_workspace()
        && !s.unified_title
        && s.settings.interface.toolbar != ToolbarBehavior::Hidden
}

pub(super) fn separate(s: &Workspace) -> bool {
    enabled(s) && s.settings.interface.toolbar == ToolbarBehavior::OnHover
}

/// A single foreground report ties the branch and PR to the same repository.
/// The program supplies names, never a URL. Keep them to unreserved path characters.
struct Github<'a> {
    slug: &'a str,
    repo: &'a str,
    branch: Option<&'a str>,
    action: Action<'a>,
}

enum Action<'a> {
    Repository,
    PullRequest(u64),
    BranchPulls(&'a str),
}

impl<'a> Github<'a> {
    fn parse(report: &'a str) -> Option<Self> {
        if report.len() > 192 {
            return None;
        }
        let mut fields = report.split(' ');
        let slug = fields.next()?;
        let (owner, repo) = slug.split_once('/')?;
        let safe = |s: &str| {
            !s.is_empty()
                && !s.starts_with('.')
                && !s.contains("..")
                && s.bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
        };
        if owner.is_empty()
            || !owner
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
            || !safe(repo)
        {
            return None;
        }
        let branch = fields.next();
        if branch.is_some_and(|name| !name.split('/').all(safe)) {
            return None;
        }
        let action = match (branch, fields.next()) {
            (None, _) | (_, Some("=")) => Action::Repository,
            (Some(branch), None) => Action::BranchPulls(branch),
            (_, Some(pr)) => {
                let digits = pr.strip_prefix('#')?;
                if !digits.bytes().all(|b| b.is_ascii_digit()) || digits.starts_with('0') {
                    return None;
                }
                Action::PullRequest(digits.parse().ok()?)
            }
        };
        fields.next().is_none().then_some(Self {
            slug,
            repo,
            branch,
            action,
        })
    }

    fn destination(&self) -> (String, String) {
        let root = format!("https://github.com/{}", self.slug);
        match self.action {
            Action::Repository => ("GitHub".into(), root),
            Action::PullRequest(n) => (format!("PR #{n}"), format!("{root}/pull/{n}")),
            Action::BranchPulls(branch) => (
                "PRs".into(),
                format!("{root}/pulls?q=is%3Apr+is%3Aopen+head%3A{branch}"),
            ),
        }
    }
}

fn label(value: &str) -> El {
    text(value.to_owned())
        .font(medium(12.5))
        .color(rgb(muted()))
        .min_w(0.)
        .truncate()
        .shrink()
}

fn button(key: &'static str, title: &str, mark: El) -> El {
    chip_press(
        row()
            .key(key)
            .role("button")
            .label(title.to_owned())
            .h(30.)
            .px(6.)
            .gap(5.)
            .center_y()
            .radius(6.)
            .hover(tint(0.07))
            .shrink()
            .min_w(0.)
            .child(mark)
            .child(label(title)),
    )
}

fn link(key: &'static str, title: &str, icon: &'static Icon, url: String) -> El {
    button(key, title, glyph(icon, 17., rgb(muted())))
        .help(url.clone())
        .on_press(move |s: &mut Workspace| s.open_link(url.clone()))
}

/// How long the tab's program has been running, short and in full.
fn running(s: &Workspace) -> Option<(String, String)> {
    let model = s.model();
    let window = model.window()?;
    let id = window.window_id.as_deref()?;
    if !model.connected || !s.tab_activity_shown(s.active, id) {
        return None;
    }
    let activity = tab_activity(model, window);
    if !terminals::running(&activity) {
        return None;
    }
    let now = Instant::now();
    let age = s.tab_clock(
        s.active,
        model.selected.as_deref()?,
        id,
        ProgramState::Working,
        now,
    );
    let Some(age) = age.filter(|_| activity.state == ProgramState::Working) else {
        return Some(("Running".into(), "Running".into()));
    };
    let time = age.short(now);
    Some(if age.reported {
        let full = format!("Reported {time} ago");
        (full.clone(), full)
    } else {
        let full = format!("Running for {time}");
        (time, full)
    })
}

/// Closes the tab under this line, as its row's middle-click does. The key names the tab, so
/// a press that is held while another tab comes to the front closes neither.
fn close(s: &Workspace) -> Option<El> {
    let model = s.model();
    let host = s.active;
    let session = model.selected.clone()?;
    let window = model.window()?.window_id.clone()?;
    let key = format!("project-close:{host}:{window}");
    let press = model
        .connected
        .then_some(move |s: &mut Workspace, tx: &mut Tx| {
            close_tab(s, host, &session, &window, tx);
            tx.blur();
        });
    Some(pane_header::button(
        key,
        &CLOSE,
        "Close tab",
        s.shortcut_help("Close tab", "client.tab.close"),
        rgb(muted()),
        true,
        press,
    ))
}

/// The panes, under this line of their own while the toolbar shows only on hover.
pub(super) fn above(s: &Workspace, panes: El, toasts: &mut Option<Toasts>) -> El {
    if !separate(s) {
        return panes;
    }
    // A notice over the X would hide it and let a click beside Dismiss through to it.
    if let Some(stack) = toasts {
        stack.avoid([0., 0., s.viewport[0] / s.ui_scale(), TOOLBAR]);
    }
    // The hover toolbar covers this strip without moving the terminal.
    col()
        .key("project-pane")
        .grow(1.)
        .h_full()
        .min_w(0.)
        .child(
            context(s, true)
                .children(close(s))
                .w_full()
                .pl(2.)
                .pr(8.)
                .window_drag(),
        )
        .child(panes.h(0.).min_h(0.))
}

pub(super) fn context(s: &Workspace, show_host: bool) -> El {
    let compact = separate(s) && s.viewport[0] / s.ui_scale() - super::sidebar::width(s) < 540.;
    let model = s.model();
    let facts = model
        .window()
        .map(|w| tab_facts(model, w))
        .unwrap_or_default();
    let github = facts
        .github
        .as_deref()
        .and_then(Github::parse)
        .filter(|_| model.connected);
    let github_repo = github.as_ref().map(|git| git.repo);
    let repo = facts.repo.as_deref();
    let name = github_repo.or(repo).unwrap_or("Open project");
    let mark = match repo.or(github_repo) {
        Some(key) => project_icons::task_mark(s, key, 22.),
        None => project_icons::mark(s, name, 22.),
    };
    let project = button("project-context-name", name, mark)
        .max_w(200.)
        .help("Open project")
        .on_press(|s: &mut Workspace, _: &mut Tx| s.open_projects());
    let mut bar = row()
        .key("project-context")
        .h(TOOLBAR)
        .center_y()
        .gap(4.)
        .min_w(0.)
        .child(project);
    if let Some(git) = github {
        if let Some(branch) = git.branch {
            bar = bar.child(label("/")).child(
                link(
                    "project-branch",
                    branch,
                    prompts::icon_for(Some(PromptIcon::Branch)),
                    format!("https://github.com/{}/tree/{branch}", git.slug),
                )
                .max_w(280.),
            );
        }
        let (target, url) = git.destination();
        bar = bar.child(link(
            "project-github",
            &target,
            prompts::icon_for(Some(PromptIcon::Link)),
            url,
        ));
    }
    if let Some((time, full)) = running(s) {
        bar = bar.child(
            text(time)
                .key("project-runtime")
                .label(full.clone())
                .font(ui(11.))
                .color(rgb(muted()))
                .ml(4.)
                .help(full),
        );
    }
    bar = bar.child(el().grow(1.).min_w(8.));
    if show_host {
        let host = &s.settings.hosts[s.active].label;
        bar = bar.child(glyph(s.host_icon(s.active), 16., rgb(muted())).help(host.clone()));
        if !compact {
            bar = bar.child(label(host).max_w(125.).help_when_truncated(host.clone()));
        }
    }
    bar
}

#[test]
fn only_plain_github_identifiers_make_links() {
    for bad in [
        "https://other.example/team/studio",
        "a@github.com/repo",
        "team/store/pull/1",
        "team/..",
        "team/repo ../other",
        "team/repo fix?q",
        "team/repo fix#foo",
        "team/repo fix//bug",
        "team/repo fix #0",
        "team/repo fix #+7",
        "team/repo fix = tail",
    ] {
        assert!(Github::parse(bad).is_none(), "{bad}");
    }
    assert!(Github::parse(&format!("team/repo {}", "a".repeat(190))).is_none());
    for report in ["team/repo", "team/repo trunk ="] {
        assert_eq!(
            Github::parse(report).unwrap().destination(),
            ("GitHub".into(), "https://github.com/team/repo".into())
        );
    }
    assert_eq!(
        Github::parse("team/repo fix/cart").unwrap().destination(),
        (
            "PRs".into(),
            "https://github.com/team/repo/pulls?q=is%3Apr+is%3Aopen+head%3Afix/cart".into()
        )
    );
}

//! A click on a path in a pane of another machine: what is asked of Rex there, what he sees, and
//! what this computer does with the copy.
use super::*;
use crate::app::platform::open::PORTAL_SUPPORTED;
use rex_rune::download::{Confirmation, Event, Failure, Reason, Transfer};
use std::path::PathBuf;

const PNG: &[u8] = b"\x89PNG....";

struct Bench {
    rt: Runtime<Workspace>,
    host: flume::Receiver<HostCommand>,
    /// What the desktop says of a copy.
    mime: &'static str,
    /// Goes with the copies in it.
    _folder: crate::app::scratch::Folder,
}

/// What was asked of Rex: the transfer, the path and the folder it goes to.
struct Asked {
    id: u64,
    session: String,
    path: String,
    /// What Rex calls the file.
    name: String,
    folder: PathBuf,
}

fn bench(output: &[u8]) -> Bench {
    let folder = crate::app::scratch::Folder::new("opened");
    let (mut ws, host) = tabbed_workspace("single");
    ws.settings.hosts[0].label = "epyc".into();
    ws.remote_files.folder = folder.path().join("opened");
    let (sender, _) = flume::unbounded();
    framed_terminal(&mut ws, "block:a", &sender, output);
    publish_link_terminal(&mut ws);
    let mut rt = runtime_at(ws, (1024., 700.));
    rt.on_key = Some(crate::app::input::on_window_key);
    settle(&mut rt);
    host.drain().for_each(drop);
    Bench {
        rt,
        host,
        mime: "image/png",
        _folder: folder,
    }
}

impl Bench {
    fn point(&self, row: f32, col: f32) -> (f32, f32) {
        let grid = rect(&self.rt, "grid:block:a");
        let cell = self.rt.state.metrics().cell;
        (
            grid[0] + (col + 0.5) * cell.0,
            grid[1] + (row + 0.5) * cell.1,
        )
    }

    fn hover(&mut self, row: f32, col: f32) {
        let (x, y) = self.point(row, col);
        let ctrl = Mods {
            ctrl: true,
            ..Mods::default()
        };
        let modifiers = rune::PhysicalInput::Modifiers(ctrl);
        self.rt.physical_input(modifiers);
        self.rt.pointer_move(x, y);
        settle(&mut self.rt);
    }

    fn click(&mut self, row: f32, col: f32) {
        self.hover(row, col);
        let (x, y) = self.point(row, col);
        self.rt.pointer_down(x, y);
        self.rt.pointer_up(x, y);
        let none = rune::PhysicalInput::Modifiers(Mods::default());
        self.rt.physical_input(none);
        settle(&mut self.rt);
    }

    fn asked(&self) -> Option<Asked> {
        self.host.drain().find_map(|command| match command {
            HostCommand::Download(request) => {
                assert!(request.temporary, "no download of his");
                Some(Asked {
                    id: request.id,
                    session: request.session,
                    name: request.path.rsplit('/').next().unwrap().into(),
                    path: request.path,
                    folder: request.directory,
                })
            }
            _ => None,
        })
    }

    fn event(&mut self, asked: &Asked, event: Event) {
        self.rt.update(|s, tx| {
            let list = &mut s.hosts[0].model.downloads;
            if !list.iter().any(|t| t.id == asked.id) {
                let (path, folder) = (asked.path.clone(), asked.folder.clone());
                let (session, block) = ("s".into(), "block:a".into());
                let mut new = Transfer::new(asked.id, session, block, path, folder, 0);
                new.temporary = true;
                list.push(new);
            }
            let transfer = list.iter_mut().find(|t| t.id == asked.id).unwrap();
            assert!(transfer.apply(event));
            s.process_downloads(0, tx);
        });
        settle(&mut self.rt);
    }

    fn begun(&mut self, asked: &Asked, hint: u64, confirmation: Option<Confirmation>) {
        let begun = Event::Begun {
            resolved: asked.path.clone(),
            name: asked.name.clone(),
            hint,
            confirmation,
        };
        self.event(asked, begun);
    }

    fn arrives(&mut self, asked: &Asked, content: &[u8]) -> PathBuf {
        self.arrives_short_of(asked, content, None)
    }

    fn arrives_short_of(
        &mut self,
        asked: &Asked,
        content: &[u8],
        short_of: Option<u64>,
    ) -> PathBuf {
        self.begun(asked, 80_000_000, None);
        let path = asked.folder.join(&asked.name);
        std::fs::write(&path, content).unwrap();
        let saved = Event::Saved {
            path: path.clone(),
            bytes: content.len() as u64,
            short_of,
        };
        self.event(asked, saved);
        self.looked_at();
        path
    }

    /// The desktop has said what the copy is.
    fn looked_at(&mut self) {
        let mime = self.mime;
        self.rt.update(|s, _| {
            for arrived in std::mem::take(&mut s.remote_files.arrived) {
                s.copy_is(arrived, Some(mime));
            }
        });
        settle(&mut self.rt);
    }

    fn shows(&self, text: &str) -> bool {
        let elements = self.rt.elements();
        elements.iter().any(|e| e.text.as_deref() == Some(text))
    }

    fn answer(&mut self, reveal: bool) {
        self.rt.update(|s, tx| s.confirm_link(reveal, tx));
        settle(&mut self.rt);
    }

    fn notices(&self) -> Vec<&str> {
        let notices = self.rt.state.notices.iter();
        notices.map(|n| n.text.as_str()).collect()
    }

    fn opened(&self) -> Vec<PathBuf> {
        let opened = self.rt.state.opened_links.iter();
        opened.map(PathBuf::from).collect()
    }
}

fn server(said: &str) -> Event {
    Event::Failed(Failure::Server(said.into()))
}

#[test]
fn a_picture_on_another_machine_opens_with_one_click() {
    if !PORTAL_SUPPORTED {
        return;
    }
    // The same path is on this computer, too. It must never be the one that opens.
    let here = crate::app::scratch::Folder::new("here");
    let local = here.path().join("a.png");
    std::fs::write(&local, PNG).unwrap();
    let mut b =
        bench(format!("\x1b]8;;file://{}\x1b\\shot\x1b]8;;\x1b\\", local.display()).as_bytes());
    b.hover(0., 1.);
    let help: Vec<_> = b.rt.elements().into_iter().filter_map(|e| e.help).collect();
    let tooltip = format!("Ctrl+click to open {} from epyc", local.display());
    assert!(help.contains(&tooltip), "{help:?}");

    b.click(0., 1.);
    assert!(b.rt.state.panel.is_none(), "no question");
    assert_eq!(b.notices(), ["Copying a.png from epyc…"]);
    let asked = b.asked().expect("asked Rex on epyc");
    assert_eq!(asked.path, local.to_str().unwrap());
    // A second click while it loads asks for nothing more.
    b.click(0., 1.);
    assert!(b.asked().is_none());

    b.begun(&asked, 80_000_000, None);
    b.event(
        &asked,
        Event::Progress {
            received: 12_400_000,
        },
    );
    assert_eq!(b.notices(), ["Copying a.png from epyc · 12.4 of 80 MB"]);
    assert_eq!(b.rt.state.download_rows().len(), 1, "it can be cancelled");
    let copy = asked.folder.join("a.png");
    std::fs::write(&copy, PNG).unwrap();
    let saved = Event::Saved {
        path: copy.clone(),
        bytes: 12,
        short_of: None,
    };
    b.event(&asked, saved);
    assert!(b.opened().is_empty() && b.notices().len() == 1, "not yet");
    b.looked_at();
    assert_eq!(b.opened(), std::slice::from_ref(&copy));
    assert!(b.notices().is_empty(), "{:?}", b.notices());
    assert!(b.rt.state.download_rows().is_empty(), "no download of his");

    // Another file of this name has a folder of its own.
    b.click(0., 1.);
    let again = b.asked().unwrap();
    assert_ne!(again.folder, asked.folder);
    assert!(copy.exists());
}

#[test]
fn a_file_that_can_do_more_asks_first_and_names_its_machine() {
    if !PORTAL_SUPPORTED {
        return;
    }
    let mut b = bench(b"/srv/notes.txt\r\n/srv/run.sh\r\n/srv/tool.txt");
    b.click(0., 3.);
    assert!(b.asked().is_none(), "nothing is copied before his answer");
    assert!(b.shows("Open this file from epyc?"));
    assert!(b.shows("/srv/notes.txt"));
    assert!(focused(&b.rt).is_some_and(|p| p.ends_with("cancel-link")));
    press(&mut b.rt, Key::Enter);
    assert!(b.rt.state.panel.is_none() && b.asked().is_none());

    for (row, content, reveal, opens) in [
        (0., &b"hello"[..], false, true),
        (0., b"hello", true, false),
        (1., b"echo", false, false),
        // Rex doesn't say that a file may run, but its content does.
        (2., b"#!/bin/sh\n", false, false),
        (2., b"\x7fELF", false, false),
    ] {
        b.rt.state.opened_links.clear();
        b.rt.state.downloads.shown.clear();
        b.click(row, 3.);
        b.answer(reveal);
        let asked = b.asked().unwrap();
        assert_eq!(b.notices().len(), 1, "{:?}", b.notices());
        let copy = b.arrives(&asked, content);
        let (opened, shown) = if opens {
            (vec![copy], vec![])
        } else {
            (vec![], vec![copy])
        };
        assert_eq!((b.opened(), &b.rt.state.downloads.shown), (opened, &shown));
        assert!(b.notices().is_empty());
    }
}

#[test]
fn a_picture_that_is_none_asks_first() {
    if !PORTAL_SUPPORTED {
        return;
    }
    for (content, mime, runs) in [
        (&b"#!/bin/sh\n"[..], "image/png", true),
        (b"[Desktop Entry]\n", "image/png", true),
        (b"MZ\0\0free", "application/x-dosexec", true),
        (b"%PDF-1.7", "application/pdf", false),
        (b"GIF89a,a,b\n1,2,3\n", "text/csv", false),
        (b"", "", false),
    ] {
        let mut b = bench(b"/srv/a.png");
        b.mime = mime;
        b.click(0., 3.);
        let asked = b.asked().unwrap();
        let copy = b.arrives(&asked, content);
        assert!(b.opened().is_empty() && b.rt.state.downloads.shown.is_empty());
        assert!(b.shows("Open this file from epyc?") && b.shows("/srv/a.png"));
        assert!(focused(&b.rt).is_some_and(|p| p.ends_with("cancel-link")));
        assert_eq!(
            b.notices(),
            ["a.png is empty or isn't what its name says. Rex Rune is asking before opening it."]
        );
        b.answer(false);
        assert!(b.rt.state.panel.is_none() && b.asked().is_none());
        let shown = b.rt.state.downloads.shown.clone();
        let (opened, shown) = (b.opened() == [copy.clone()], shown == [copy]);
        assert_eq!((opened, shown), (!runs, runs));
    }
}

#[test]
fn every_failure_says_what_and_where() {
    if !PORTAL_SUPPORTED {
        return;
    }
    let large = Confirmation {
        reason: Reason::Large,
        hint: 3_200_000_000,
        free: None,
    };
    for (event, says) in [
        (
            server("not found: /srv/a.png does not exist"),
            "Couldn't find /srv/a.png on epyc.",
        ),
        (
            server("not a regular file: /srv/a.png is a directory"),
            "/srv/a.png on epyc is a folder. Rex Rune only opens files.",
        ),
        (
            server("opening /srv/a.png: open /srv/a.png: permission denied"),
            "Rex on epyc doesn't have permission to read /srv/a.png.",
        ),
        (
            server("not a regular file: /srv/a.png is a p---------"),
            "Rex Rune can't open /srv/a.png on epyc. It isn't a regular file.",
        ),
        (
            Event::Failed(Failure::ConnectionLost),
            "The connection to epyc dropped while copying a.png. Nothing opened. Click the link again.",
        ),
        (
            Event::Failed(Failure::ServerTooOld),
            "Rex on epyc is too old to send files; update Rex there.",
        ),
        (
            Event::Failed(Failure::Stalled),
            "Couldn't copy a.png from epyc: no data for 30 seconds",
        ),
        (
            Event::Begun {
                resolved: "/srv/a.png".into(),
                name: "a.png".into(),
                hint: large.hint,
                confirmation: Some(large),
            },
            "a.png on epyc is 3.2 GB. That's too large to open directly. Use \"Download file…\" in the pane's menu.",
        ),
    ] {
        let mut b = bench(b"/srv/a.png");
        b.click(0., 3.);
        let asked = b.asked().unwrap();
        b.event(&asked, event);
        assert_eq!(b.notices(), [says]);
        assert!(!asked.folder.exists(), "no empty folder stays");
        assert!(b.opened().is_empty() && b.rt.state.panel.is_none());
        let cancelled = b
            .host
            .drain()
            .any(|c| matches!(c, HostCommand::DownloadCancel(_)));
        assert_eq!(cancelled, says.contains("too large"));
    }
}

#[test]
fn a_broken_path_opens_the_file_that_is_there() {
    if !PORTAL_SUPPORTED {
        return;
    }
    // The first row fills all 40 columns, so the next word may belong to the path.
    let short = "/srv/a-folder-with-a-long-nam/shot.png";
    let joined = format!("{short}then.png");
    let output = format!("  {short}\r\n  then.png");
    for found in [0, 1, 2] {
        let mut b = bench(output.as_bytes());
        b.click(0., 4.);
        let first = b.asked().unwrap();
        assert_eq!(first.path, joined);
        if found == 0 {
            let copy = b.arrives(&first, PNG);
            assert_eq!(b.opened(), [copy]);
            continue;
        }
        b.event(&first, server("not found: it does not exist"));
        let second = b.asked().unwrap();
        assert_eq!(second.path, short);
        assert_eq!(b.notices().len(), 1, "still loading: {:?}", b.notices());
        if found == 1 {
            let copy = b.arrives(&second, PNG);
            assert_eq!(b.opened(), [copy]);
        } else {
            b.event(&second, server("not found: it does not exist"));
            let says = format!("Couldn't find {joined} on epyc.");
            assert_eq!(b.notices(), [says]);
        }
    }
}

#[test]
fn a_file_that_is_no_picture_is_asked_about_by_its_own_name() {
    if !PORTAL_SUPPORTED {
        return;
    }
    // The first row fills all 40 columns, so both rows together are a picture's path, too.
    let log = "/srv/a-folder-with-a-long-name/output.l";
    let log = format!("{log}{}", "g".repeat(40 - log.len()));
    let output = format!("{log}\r\n/srv/shots/a.png\r\n/srv/notes.txt");
    let mut b = bench(output.as_bytes());
    b.click(0., 4.);
    let first = b.asked().unwrap();
    assert_eq!(first.path, format!("{log}/srv/shots/a.png"));
    b.event(&first, server("not found: it does not exist"));
    assert!(b.asked().is_none(), "nothing is copied before his answer");
    assert!(b.notices().is_empty(), "{:?}", b.notices());
    assert!(b.shows("Open this file from epyc?") && b.shows(&log));
    b.answer(false);
    let second = b.asked().unwrap();
    assert_eq!(second.path, log);
    let copy = b.arrives(&second, b"text");
    assert_eq!(b.opened(), [copy]);

    // Only the file in the question was agreed to, so a picture is asked about here, too.
    let mut b = bench(b"\x1b]8;;file:///srv/a.png:2\x1b\\shot\x1b]8;;\x1b\\");
    b.click(0., 1.);
    assert!(b.shows("/srv/a.png:2"));
    b.answer(false);
    let first = b.asked().unwrap();
    b.event(&first, server("not found: it does not exist"));
    assert!(b.asked().is_none() && b.shows("/srv/a.png"));
    b.answer(true);
    let second = b.asked().unwrap();
    assert_eq!(second.path, "/srv/a.png");
    let copy = b.arrives(&second, PNG);
    assert_eq!(b.rt.state.downloads.shown, [copy]);
}

#[test]
fn a_question_that_cannot_be_asked_now_says_so() {
    if !PORTAL_SUPPORTED {
        return;
    }
    let log = "/srv/a-folder-with-a-long-name/output-log";
    let output = format!("{}\r\n/srv/shots/a.png\r\n/srv/notes.txt", &log[..40]);
    let mut b = bench(output.as_bytes());
    b.click(0., 4.);
    let first = b.asked().unwrap();
    b.click(2., 4.);
    b.event(&first, server("not found: it does not exist"));
    assert!(b.shows("/srv/notes.txt") && b.asked().is_none());
    assert_eq!(b.notices().len(), 1);
    assert!(b.notices()[0].contains("while another dialog is open"));
}

#[test]
fn a_copy_that_cannot_be_asked_about_now_says_so() {
    if !PORTAL_SUPPORTED {
        return;
    }
    let mut b = bench(b"/srv/a.png\r\n/srv/notes.txt");
    b.click(0., 3.);
    let asked = b.asked().unwrap();
    b.click(1., 3.);
    b.mime = "text/plain";
    b.arrives(&asked, b"text");
    assert!(b.shows("/srv/notes.txt") && b.opened().is_empty());
    assert!(b.notices()[0].starts_with("a.png arrived from epyc. Nothing opened."));
}

#[test]
fn cancel_stops_every_meaning_of_the_text() {
    if !PORTAL_SUPPORTED {
        return;
    }
    let output = b"  /srv/a-folder-with-a-long-nam/shot.png\r\n  then.png";
    let cancel = |b: &mut Bench, asked: &Asked| {
        b.rt.update(|s, _| s.cancel_download(s.hosts[0].id, asked.id));
    };
    // Rex can answer before it hears of the cancel.
    let mut b = bench(output);
    b.click(0., 4.);
    let first = b.asked().unwrap();
    cancel(&mut b, &first);
    b.event(&first, server("not found: it does not exist"));
    assert!(b.asked().is_none() && b.notices().is_empty());
    assert!(!first.folder.exists());

    let mut b = bench(output);
    b.click(0., 4.);
    let first = b.asked().unwrap();
    cancel(&mut b, &first);
    // A click after it is a new one.
    b.click(0., 4.);
    let again = b.asked().unwrap();
    let copy = b.arrives(&first, PNG);
    assert!(b.opened().is_empty() && b.notices().len() == 1);
    assert!(!copy.exists() && !first.folder.exists());
    let copy = b.arrives(&again, PNG);
    assert_eq!(b.opened(), [copy]);
}

#[test]
fn a_copy_that_came_up_short_does_not_open() {
    if !PORTAL_SUPPORTED {
        return;
    }
    let mut b = bench(b"/srv/a.png");
    b.click(0., 3.);
    let asked = b.asked().unwrap();
    let copy = b.arrives_short_of(&asked, PNG, Some(80_000_000));
    assert!(b.opened().is_empty() && b.rt.state.downloads.shown.is_empty());
    assert!(!copy.exists() && !asked.folder.exists());
    let says = format!(
        "a.png on epyc shrank while Rex Rune copied it. Only {} of 80 MB arrived. Nothing \
         opened. The partial copy was deleted. Click the link again.",
        rex_rune::download::size_text(PNG.len() as u64)
    );
    assert_eq!(b.notices(), [says]);
}

#[test]
fn copies_push_no_download_out_of_the_list() {
    use rex_rune::download::{KEEP_FINISHED, push};
    let mut list = Vec::new();
    for id in 0..2 * KEEP_FINISHED as u64 {
        for temporary in [false, true] {
            let mut t = Transfer::new(id, "s".into(), "b".into(), "f".into(), "/d".into(), 1);
            t.temporary = temporary;
            t.apply(Event::Cancelled);
            // His downloads come first, all the copies after them.
            if temporary || id < KEEP_FINISHED as u64 {
                push(&mut list, t);
            }
        }
    }
    let his = list.iter().filter(|t| !t.temporary);
    assert!(his.map(|t| t.id).eq(0..KEEP_FINISHED as u64));
    assert_eq!(list.len(), 2 * KEEP_FINISHED, "old copies go, too");
}

#[test]
fn two_files_of_one_name_have_a_notice_each() {
    if !PORTAL_SUPPORTED {
        return;
    }
    let mut b = bench(b"/a/video.png\r\n/b/video.png");
    b.click(0., 3.);
    let one = b.asked().unwrap();
    b.click(1., 3.);
    let two = b.asked().unwrap();
    assert_eq!(b.notices(), ["Copying video.png from epyc…"; 2]);
    b.begun(&two, 80_000_000, None);
    b.event(
        &two,
        Event::Progress {
            received: 12_400_000,
        },
    );
    let progress = "Copying video.png from epyc · 12.4 of 80 MB";
    assert_eq!(b.notices(), ["Copying video.png from epyc…", progress]);
    b.arrives(&one, PNG);
    assert_eq!(b.notices(), [progress]);
}

#[test]
fn a_path_that_leads_to_another_kind_of_file_only_shows_its_folder() {
    if !PORTAL_SUPPORTED {
        return;
    }
    for (asks, output) in [(false, &b"/srv/a.png"[..]), (true, b"/srv/a.txt")] {
        let mut b = bench(output);
        b.click(0., 3.);
        if asks {
            b.answer(false);
        }
        let mut asked = b.asked().unwrap();
        asked.name = "page.html".into();
        let copy = b.arrives(&asked, PNG);
        assert!(b.opened().is_empty() && b.rt.state.panel.is_none());
        assert_eq!(b.rt.state.downloads.shown, [copy]);
        assert_eq!(b.notices().len(), 1);
        assert!(b.notices()[0].contains("page.html"), "{:?}", b.notices());
    }
}

#[test]
fn rex_is_asked_in_the_session_of_the_pane() {
    if !PORTAL_SUPPORTED {
        return;
    }
    let mut b = bench(b"/srv/a.txt");
    let key = b.rt.state.term_key("block:a");
    let model = b.rt.state.terminals[&key].connection.model.clone();
    model.lock().unwrap().session = "its own".into();
    b.click(0., 3.);
    // Another session comes to the front before he answers.
    b.rt.update(|s, _| s.hosts[0].model.selected = Some("other".into()));
    b.rt.update(|s, tx| s.confirm_link(false, tx));
    assert_eq!(b.asked().unwrap().session, "its own");
}

#[test]
fn a_changed_connection_and_a_removed_host_leave_no_silence() {
    if !PORTAL_SUPPORTED {
        return;
    }
    let mut b = bench(b"/srv/a.png");
    let target = rex_target(&b);
    b.rt.update(|s, _| {
        let key = s.term_key("block:a");
        s.hosts[0].model.connection_epoch += 1;
        s.activate_link(&key, target);
    });
    assert!(b.asked().is_none());
    assert_eq!(
        b.notices(),
        ["The terminal connection changed. Click the link again."]
    );

    let mut b = bench(b"/srv/a.png");
    b.click(0., 3.);
    b.rt.update(|s, _| s.forget_remote_files(s.hosts[0].id));
    assert!(b.notices().is_empty(), "nothing loads any more");
}

#[test]
fn a_short_path_shows_where_it_leads_and_opens_that() {
    if !PORTAL_SUPPORTED {
        return;
    }
    let mut b = bench(b"docs/shot.png\r\n~/report.html");
    b.hover(0., 3.);
    let term = |b: &Bench| b.rt.state.term_key("block:a");
    assert!(
        b.rt.state.terminals[&term(&b)].link.is_none(),
        "no folder yet"
    );

    let moves = |b: &mut Bench, cwd: &str| {
        let place = rex_rune::connection::titles::Place {
            cwd: Some(cwd.into()),
            home: Some("/home/u".into()),
            shell: None,
        };
        b.rt.update(|s, _| {
            s.hosts[0].model.places.insert("block:a".into(), place);
            s.note_places(0);
        });
        settle(&mut b.rt);
    };
    let shows = |b: &Bench, help: &str| {
        b.rt.elements()
            .iter()
            .any(|e| e.help.as_deref() == Some(help))
    };
    moves(&mut b, "/srv/site");
    b.hover(0., 4.);
    assert!(shows(
        &b,
        "Ctrl+click to open /srv/site/docs/shot.png from epyc"
    ));
    // The program goes elsewhere while he points at it.
    moves(&mut b, "/srv/other");
    assert!(shows(
        &b,
        "Ctrl+click to open /srv/other/docs/shot.png from epyc"
    ));
    b.click(0., 4.);
    assert_eq!(b.asked().unwrap().path, "/srv/other/docs/shot.png");

    b.hover(1., 4.);
    assert!(shows(&b, "Ctrl+click to open the page /home/u/report.html"));
}

#[test]
fn a_tooltip_names_each_picture_that_a_click_can_open() {
    if !PORTAL_SUPPORTED {
        return;
    }
    let mut b = bench(b"  /srv/a-folder-with-a-long-nam/shot.png");
    let shows = |b: &Bench, help: &str| {
        let elements = b.rt.elements();
        elements.iter().any(|e| e.help.as_deref() == Some(help))
    };
    let first = "/srv/a-folder-with-a-long-nam/shot.png";
    b.hover(0., 6.);
    assert!(shows(&b, &format!("Ctrl+click to open {first} from epyc")));
    // The program prints the next row while he points at the first.
    let prints = |b: &mut Bench, next: &str| {
        let mut terminal = ghostty_vt::Terminal::new(ghostty_vt::TerminalOptions {
            cols: 40,
            rows: 4,
            max_scrollback: 0,
        })
        .unwrap();
        terminal.vt_write(format!("  {first}\r\n  {next}").as_bytes());
        let mut frame = rex_rune::terminal::Renderer::new()
            .unwrap()
            .frame(&terminal)
            .unwrap();
        b.rt.update(|s, _| {
            let key = s.term_key("block:a");
            let term = s.terminals.get_mut(&key).unwrap();
            frame.stream_epoch = term.frame.as_ref().unwrap().stream_epoch;
            term.frame = Some(std::sync::Arc::new(frame));
            term.look_again(true);
        });
        settle(&mut b.rt);
    };
    prints(&mut b, "then.png");
    let both = format!("Ctrl+click to open {first}then.png or {first} from epyc");
    assert!(shows(&b, &both));
    prints(&mut b, "then.html");
    let page = format!("Ctrl+click to open the page {first}then.html");
    assert!(shows(&b, &page));
}

fn rex_target(b: &Bench) -> Target {
    let options = rex_rune::links::LinkOptions {
        remote: true,
        ..Default::default()
    };
    let frame = b.rt.state.terminals[&b.rt.state.term_key("block:a")]
        .frame
        .clone();
    frame.unwrap().link_at_with(3, options).unwrap().target
}

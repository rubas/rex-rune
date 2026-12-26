//! What a path in a remote pane leads to, also as Claude Code 2.1.358 draws one.
use super::*;
use crate::terminal::Renderer;
use ghostty_vt::{Terminal, TerminalOptions};

const REMOTE: LinkOptions = LinkOptions {
    files: false,
    apps: true,
    pages: true,
    remote: true,
};

fn frame(cols: u16, output: &str) -> Frame {
    let mut terminal = Terminal::new(TerminalOptions {
        cols,
        rows: 12,
        max_scrollback: 0,
    })
    .unwrap();
    terminal.vt_write(output.as_bytes());
    Renderer::new().unwrap().frame(&terminal).unwrap()
}

fn at(frame: &Frame, row: usize, col: usize) -> Option<Link> {
    frame.link_at_with(row * frame.cols as usize + col, REMOTE)
}

fn names(link: Option<Link>) -> Vec<String> {
    match link.map(|l| l.target) {
        Some(Target::RemotePath(file)) => file.names().to_vec(),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_remote_path_is_never_a_local_one() {
    let f = frame(60, "See /srv/shot.png, /srv/a.html\r\n(/srv/notes.txt).");
    assert_eq!(names(at(&f, 0, 6)), ["/srv/shot.png"]);
    assert_eq!(at(&f, 0, 17), None, "the comma");
    assert!(matches!(at(&f, 0, 20).unwrap().target, Target::Page(_)));
    let link = at(&f, 1, 3).unwrap();
    assert_eq!((link.start, link.end), (61, 74));
    // Without the options of a remote pane it is no link at all.
    assert_eq!(f.link_at(6), None);
}

#[test]
fn a_place_in_a_file_leads_to_the_file() {
    let f = frame(60, "/srv/main.rs:12:5: error\r\n/srv/odd:7");
    assert_eq!(names(at(&f, 0, 2)), ["/srv/main.rs", "/srv/main.rs:12:5"]);
    assert_eq!(names(at(&f, 1, 2)), ["/srv/odd", "/srv/odd:7"]);
}

#[test]
fn markdown_pictures_and_links_lead_to_their_path() {
    let f = frame(
        60,
        "![](/srv/a.png) ![the level](/srv/b.png), [x](/srv/c_(1).png)",
    );
    assert_eq!(names(at(&f, 0, 6)), ["/srv/a.png"]);
    assert_eq!(at(&f, 0, 1), None, "the marks before it");
    assert_eq!(names(at(&f, 0, 32)), ["/srv/b.png"]);
    assert_eq!(names(at(&f, 0, 50)), ["/srv/c_(1).png"]);
}

#[test]
fn a_file_address_leads_there_unless_it_names_a_machine() {
    let here = gethostname::gethostname().into_string().unwrap();
    for (uri, leads) in [
        ("file:///srv/a%20b.mp4".to_owned(), true),
        ("file://localhost/srv/a%20b.mp4".into(), true),
        // The sandbox of a Nix build is called localhost.
        (format!("file://{here}/srv/a%20b.mp4"), here == "localhost"),
        ("file://other.invalid/srv/a%20b.mp4".into(), false),
    ] {
        let f = frame(60, &format!("\x1b]8;;{uri}\x1b\\the video\x1b]8;;\x1b\\"));
        let link = at(&f, 0, 2);
        assert_eq!(link.is_some(), leads, "{uri}");
        if leads {
            assert_eq!(names(link), ["/srv/a b.mp4"]);
        }
    }
}

/// Claude Code moves the cursor to the next row itself, so the terminal sees no wrap.
#[test]
fn a_path_that_the_program_broke_at_the_edge_is_joined() {
    let f = frame(
        20,
        "  - /srv/long-folder\r\x1b[B    /and-another/fil\r\x1b[B    e.mp4, watch it",
    );
    let whole = "/srv/long-folder/and-another/file.mp4";
    for (row, col) in [(0, 5), (0, 19), (1, 4), (1, 19), (2, 4), (2, 8)] {
        let link = at(&f, row, col).unwrap();
        assert_eq!((link.start, link.end), (4, 48), "{row}:{col}");
        assert_eq!(names(Some(link))[0], whole, "{row}:{col}");
    }
    // The other meanings of the same rows, longest first: only Rex there can tell.
    let first = [
        whole,
        "/srv/long-folder/and-another/fil",
        "/srv/long-folder",
    ];
    assert_eq!(names(at(&f, 0, 5)), first);
    assert_eq!(
        names(at(&f, 1, 5)),
        [whole, "/and-another/file.mp4", first[1], "/and-another/fil"]
    );
    for (row, col) in [(1, 2), (2, 1), (2, 9), (2, 12)] {
        assert_eq!(at(&f, row, col), None, "{row}:{col}");
    }
}

#[test]
fn rows_that_do_not_fill_the_width_are_not_joined() {
    let f = frame(
        20,
        "  /srv/folder/a.png\r\n  then\r\n  /srv/exactly/b.png\r\n  then",
    );
    assert_eq!(names(at(&f, 0, 4)), ["/srv/folder/a.png"]);
    // This one ends at the edge, so the next word may belong to it.
    assert_eq!(
        names(at(&f, 2, 4)),
        ["/srv/exactly/b.png", "/srv/exactly/b.pngthen"]
    );
    assert_eq!(at(&f, 1, 3), None);
    // A frame around the text ends a path.
    let boxed = frame(
        20,
        "\u{2502}/srv/long-folder-x\u{2502}\r\n\u{2502}and/b.png\u{2502}",
    );
    assert_eq!(names(at(&boxed, 0, 4)), ["/srv/long-folder-x"]);
}

#[test]
fn a_broken_page_is_joined_only_when_no_other_page_is_meant() {
    let f = frame(20, "  /srv/a-long-folder\r\n  /report.html");
    let link = at(&f, 0, 4).unwrap();
    assert_eq!(
        link.target,
        Target::Page("/srv/a-long-folder/report.html".into())
    );
    let two = frame(20, "  /srv/folder/x.html\r\n  /srv/y.html");
    assert_eq!(
        at(&two, 0, 4).unwrap().target,
        Target::Page("/srv/folder/x.html".into())
    );
    assert_eq!(
        at(&two, 1, 4).unwrap().target,
        Target::Page("/srv/y.html".into())
    );
}

#[test]
fn soft_and_hard_breaks_mix_and_wide_characters_count_twice() {
    // 20 columns: the first break is the terminal's, the second one the program's.
    let f = frame(20, "/srv/0123456789012345/67890123456789012\r\n文.png ok");
    let link = at(&f, 0, 3);
    assert_eq!(names(link)[0], "/srv/0123456789012345/67890123456789012");
    let f = frame(20, "/srv/0123456789012345/678901234567890123\r\n文.png ok");
    let link = at(&f, 0, 3).unwrap();
    assert_eq!((link.start, link.end), (0, 45));
    assert_eq!(
        names(Some(link))[0],
        "/srv/0123456789012345/678901234567890123文.png"
    );
    let f = frame(20, "/srv/0123456789012文\r\n文");
    let link = at(&f, 0, 19).unwrap();
    assert_eq!((link.start, link.end), (0, 21));
}

#[test]
fn a_name_and_a_type_say_what_is_media() {
    use Media::{Pdf, Picture, Playable};
    for (name, kind) in [
        ("/a/b.PNG", Some(Picture)),
        ("/a/b.ico", Some(Picture)),
        ("/a/b.c.mp4", Some(Playable)),
        ("/a/b.pdf", Some(Pdf)),
        ("/a/b.svg", None),
        ("/a/b.m3u", None),
        ("/a/.pdf", None),
        (".png", None),
        ("/a/b.html", None),
        ("/a/png", None),
        ("/a.png/b", None),
        ("/a/b.sh", None),
        ("/a/b.ts", None),
    ] {
        assert_eq!(Media::of_name(name), kind, "{name}");
    }
    for (mime, kind) in [
        ("image/vnd.microsoft.icon", Some(Picture)),
        ("audio/x-hx-aac-adts", Some(Playable)),
        ("video/x-ms-asf", Some(Playable)),
        ("application/ogg", Some(Playable)),
        ("application/pdf", Some(Pdf)),
        ("image/svg+xml", None),
        ("image/svg+xml-compressed", None),
        ("image/x-eps", None),
        ("image/x-mvg", None),
        ("audio/x-mpegurl", None),
        ("text/csv", None),
        ("application/x-tar", None),
        ("application/x-dosexec", None),
        ("inode/x-empty", None),
        ("", None),
    ] {
        assert_eq!(Media::of_type(mime), kind, "{mime}");
    }
}

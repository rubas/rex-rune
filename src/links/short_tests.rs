//! What a path without its start leads to, from the folder that the server names.
use super::*;
use crate::terminal::Renderer;
use ghostty_vt::{Terminal, TerminalOptions};

const PAGES: LinkOptions = LinkOptions {
    files: false,
    apps: true,
    pages: true,
    remote: true,
};
const HERE: LinkOptions = LinkOptions {
    files: true,
    apps: true,
    pages: true,
    remote: false,
};

fn place() -> Place {
    Place {
        cwd: Some("/home/u/work/site".into()),
        home: Some("/home/u".into()),
        shell: None,
    }
}

fn at(output: &str, row: usize, col: usize, options: LinkOptions) -> Option<Link> {
    let mut terminal = Terminal::new(TerminalOptions {
        cols: 40,
        rows: 6,
        max_scrollback: 0,
    })
    .unwrap();
    terminal.vt_write(output.as_bytes());
    let frame = Renderer::new().unwrap().frame(&terminal).unwrap();
    frame.link_in(row * 40 + col, options, &place())
}

fn path(output: &str, row: usize, col: usize) -> Option<String> {
    at(output, row, col, PAGES).map(|link| link.target.as_str().to_owned())
}

#[test]
fn a_short_path_starts_where_the_program_is() {
    for (raw, whole) in [
        ("~/report.html", "/home/u/report.html"),
        ("~/notes", "/home/u/notes"),
        ("docs/report.html", "/home/u/work/site/docs/report.html"),
        ("./report.html", "/home/u/work/site/report.html"),
        ("../../a.md", "/home/u/a.md"),
        ("report.html", "/home/u/work/site/report.html"),
        ("shot.png", "/home/u/work/site/shot.png"),
        ("src/main.rs:12:5", "/home/u/work/site/src/main.rs"),
        ("~/main.rs:12", "/home/u/main.rs"),
        (".github/a.yml", "/home/u/work/site/.github/a.yml"),
        (
            "node_modules/@x/a.js",
            "/home/u/work/site/node_modules/@x/a.js",
        ),
    ] {
        assert_eq!(resolve(raw, &place()).as_deref(), Some(whole), "{raw}");
        assert_eq!(resolve(raw, &Place::default()), None, "{raw}");
    }
}

#[test]
fn a_word_that_names_no_file_is_no_link() {
    for raw in [
        "and/or",
        "origin/main",
        "1.2/1.3",
        "main.rs",
        "e.g",
        "main:docs/a.html",
        "--out=docs/a.html",
        "out=docs/a.html",
        "a.html,b.html",
        "docs/*.html",
        "$HOME/a.html",
        "~root/a.html",
        "docs/../a.html",
        "docs//a.html",
        "docs/.html",
        ".../docs/a.html",
        "old}/a.html",
        "1).pdf",
        "auth)/page.tsx",
        "../../../../../a.html",
        "docs\\a.html",
        "docs/a\u{202e}.html",
    ] {
        assert_eq!(resolve(raw, &place()), None, "{raw}");
    }
}

#[test]
fn a_short_path_is_found_in_prose_and_markdown() {
    let site = "/home/u/work/site";
    let text = "See `docs/a.html`, (b/c.png).";
    assert_eq!(path(text, 0, 6), Some(format!("{site}/docs/a.html")));
    assert_eq!(path(text, 0, 21), Some(format!("{site}/b/c.png")));
    assert_eq!(path(text, 0, 1), None);
    let text = "[~/a.html](/srv/b.html)";
    assert_eq!(path(text, 0, 14), Some("/srv/b.html".into()));
    assert_eq!(path(text, 0, 3), None);
    let text = "[Open ~/a.html](/srv/b.html)";
    assert_eq!(path(text, 0, 20), Some("/srv/b.html".into()));
    let text = "\"/srv/James'/a.html\" /srv/b.html";
    assert_eq!(path(text, 0, 14), Some("/srv/James'/a.html".into()));
    assert_eq!(path(text, 0, 25), Some("/srv/b.html".into()));
    let text = "\"/srv/Sam's old/a.html\" b/c.html";
    for col in [3, 18] {
        assert_eq!(path(text, 0, col), Some("/srv/Sam's old/a.html".into()));
    }
    assert_eq!(path(text, 0, 28), Some(format!("{site}/b/c.html")));
    let text = "[the page](docs/a.html) ![](~/b.png)";
    assert_eq!(path(text, 0, 12), Some(format!("{site}/docs/a.html")));
    assert_eq!(path(text, 0, 30), Some("/home/u/b.png".into()));
    assert_eq!(
        path("'~/my notes.md'", 0, 6),
        Some("/home/u/my notes.md".into())
    );
    assert_eq!(
        path("https://a.example/docs/a.html", 0, 25),
        Some("https://a.example/docs/a.html".into())
    );

    assert!(matches!(
        at("docs/a.html", 0, 2, PAGES).unwrap().target,
        Target::Page(_)
    ));
    assert!(matches!(
        at("docs/a.md", 0, 2, PAGES).unwrap().target,
        Target::RemotePath(_)
    ));
    assert!(matches!(
        at("docs/a.md", 0, 2, HERE).unwrap().target,
        Target::LocalPath(_)
    ));
}

#[test]
fn the_file_of_a_tool_call_is_found() {
    let whole = "/home/u/work/site/docs/a_(1).html";
    for text in ["Write(docs/a_(1).html)", "● Update(docs/a_(1).html)."] {
        assert_eq!(path(text, 0, 14).as_deref(), Some(whole), "{text}");
        assert_eq!(path(text, 0, 3), None, "the tool's name");
    }
    assert_eq!(
        path("Read(/srv/a.png)", 0, 8).as_deref(),
        Some("/srv/a.png")
    );
    for text in [
        "Copy(1).png",
        "(see Copy(1).png)",
        "Read(Copy(1).png, pages 1-5)",
    ] {
        assert_eq!(
            path(text, 0, 9).as_deref(),
            Some("/home/u/work/site/Copy(1).png"),
            "{text}"
        );
    }
    for text in [
        "Read(docs/a_1.html, lines 1-50)",
        "Bash(docs/a_1.html --all)",
    ] {
        let whole = "/home/u/work/site/docs/a_1.html";
        assert_eq!(path(text, 0, 14).as_deref(), Some(whole), "{text}");
    }
    assert_eq!(path("open(docs/a.html, 1)", 0, 8), None);
    for text in ["Fetch(demo://host/a.html)", "f(docs/a.html)"] {
        assert_eq!(path(text, 0, 7), None, "{text}");
    }
}

#[test]
fn part_of_a_broken_path_is_no_short_one() {
    // 40 columns: the program broke the path itself, and either row could be read alone.
    let start = "/srv/a-long-folder-name/and-one-more-fol";
    let text = format!("{start}\r\nder/report.html");
    assert_eq!(
        path(&text, 1, 6),
        Some("/srv/a-long-folder-name/and-one-more-folder/report.html".into())
    );
    assert_eq!(
        at(&text, 1, 6, HERE),
        None,
        "no path is put together on this computer"
    );
    let short = format!("{}\r\nder/report.html", start.replacen('/', "x", 1));
    assert_eq!(path(&short, 1, 6), None);
    let dot = "a-long-folder-name/and-one-more-of/page.\r\nhtml";
    assert_eq!(path(dot, 0, 6), None);
    let dot = "a-long-folder-name/and-one1/a-page.test.\r\nts";
    assert_eq!(path(dot, 0, 6), None);
    let ends = "a-long-folder-name/and-one-more/page.htm\r\nl is there";
    assert_eq!(path(ends, 0, 6), None);

    // A path from the home folder says where it starts.
    let text = format!("~{}\r\nder/report.html", &start[..39]);
    assert_eq!(
        path(&text, 1, 6),
        Some("/home/u/srv/a-long-folder-name/and-one-more-foder/report.html".into())
    );

    // A line across the pane, and text that ends before the edge, break nothing.
    let rule = "─".repeat(40);
    assert!(path(&format!("{rule}\r\n docs/a.html"), 1, 4).is_some());
    assert!(path("Made it:\r\ndocs/a.html", 1, 4).is_some());
    // A path is whole where the terminal wrapped, also when it ends or starts there.
    let ends = "Saved my new reports at docs/report.html for you.";
    assert!(
        path(ends, 0, 30)
            .unwrap()
            .ends_with("site/docs/report.html")
    );
    let starts = "I have saved the report for you at (((((docs/report.html)))))";
    assert!(
        path(starts, 1, 4)
            .unwrap()
            .ends_with("site/docs/report.html")
    );
    let wrapped = format!("See {}/report.html", "folder/".repeat(6));
    assert!(
        path(&wrapped.replace("//", "/"), 1, 2)
            .unwrap()
            .ends_with("folder/report.html")
    );
}

#[test]
fn part_of_a_name_that_scrolled_out_of_view_is_no_short_path() {
    let url = "https://example.org/a-folder-with-a-nam/report.html";
    let line = format!("{url}\r\nreport.html\r\n\r\n\r\n");
    assert!(path(&line, 0, 4).unwrap().starts_with("https:"));
    assert_eq!(path(&format!("{line}\r\n"), 0, 4), None);
    let bracket = line.replacen("/report.html", "/(report.html)", 1);
    assert_eq!(path(&format!("{bracket}\r\n"), 0, 4), None);
    // The next line is a whole one.
    let next = path(&format!("{line}\r\n\r\n"), 0, 4).unwrap();
    assert!(next.ends_with("site/report.html"));

    let mut terminal = Terminal::new(TerminalOptions {
        cols: 40,
        rows: 2,
        max_scrollback: 100,
    })
    .unwrap();
    let above = "a-long-folder-name/and-one-more/page.htm";
    terminal.vt_write(format!("\r\n{above}l.bak\r\n").as_bytes());
    terminal.scroll_viewport(ghostty_vt::terminal::ScrollViewport::Top);
    let frame = Renderer::new().unwrap().frame(&terminal).unwrap();
    assert!(frame.wrapped[1], "the name goes on below the pane");
    assert_eq!(frame.link_in(40 + 6, PAGES, &place()), None);
}

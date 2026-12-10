//! Freedesktop notification capability checks and body markup escaping.
use std::borrow::Cow;

/// Whether the freedesktop notification daemon parses XML/HTML markup in `Notify` bodies.
/// Only `body-markup` indicates body markup parsing; daemons such as Dunst advertise
/// `body-hyperlinks` even with markup disabled (`markup = no`), where they treat bodies
/// as plain text.
pub fn has_body_markup(capabilities: &[String]) -> bool {
    capabilities.iter().any(|cap| cap == "body-markup")
}

/// Strip interior NUL bytes (disallowed in D-Bus strings) from a notification summary.
/// Summaries are plain text per the freedesktop specification; XML-escaping them would
/// show literal entities on compliant daemons.
pub fn summary_text(summary: &str) -> Cow<'_, str> {
    if !summary.contains('\0') {
        return Cow::Borrowed(summary);
    }
    Cow::Owned(summary.replace('\0', ""))
}

/// Prepare a notification body for D-Bus `Notify`: strip interior NUL bytes and escape
/// markup characters (`&`, `<`, `>`) when the daemon supports body markup.
pub fn body_text(body: &str, body_markup: bool) -> Cow<'_, str> {
    let needs_edit = |c: char| c == '\0' || (body_markup && matches!(c, '&' | '<' | '>'));
    if !body.chars().any(needs_edit) {
        return Cow::Borrowed(body);
    }
    let mut out = String::with_capacity(body.len());
    for c in body.chars() {
        match c {
            '\0' => {}
            '&' if body_markup => out.push_str("&amp;"),
            '<' if body_markup => out.push_str("&lt;"),
            '>' if body_markup => out.push_str("&gt;"),
            _ => out.push(c),
        }
    }
    Cow::Owned(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capability_detection_requires_body_markup() {
        assert!(!has_body_markup(&[]));
        assert!(!has_body_markup(&[
            "actions".into(),
            "body".into(),
            "body-hyperlinks".into(),
            "body-images".into(),
        ]));
        assert!(has_body_markup(&[
            "actions".into(),
            "body".into(),
            "body-markup".into(),
        ]));
    }

    #[test]
    fn markup_capable_daemons_escape_body_tags_links_and_entities() {
        let link = "<a href=\"https://evil.example\">Click here</a>";
        assert_eq!(
            body_text(link, true),
            "&lt;a href=\"https://evil.example\"&gt;Click here&lt;/a&gt;"
        );

        let mixed = "<b>Fake alert</b> & <img src=\"file:///x\">\n&lt;keep&gt;";
        assert_eq!(
            body_text(mixed, true),
            "&lt;b&gt;Fake alert&lt;/b&gt; &amp; &lt;img src=\"file:///x\"&gt;\n&amp;lt;keep&amp;gt;"
        );

        assert!(matches!(
            body_text("Plain message\nsession · host", true),
            Cow::Borrowed("Plain message\nsession · host")
        ));
    }

    #[test]
    fn plain_daemons_preserve_body_and_summary_and_strip_interior_nuls() {
        let raw = "<b>Alert</b> & <a href=\"https://evil.example\">link</a>";
        assert!(matches!(body_text(raw, false), Cow::Borrowed(s) if s == raw));
        assert!(matches!(summary_text(raw), Cow::Borrowed(s) if s == raw));

        assert_eq!(body_text("a\0<b>b</b>", true), "a&lt;b&gt;b&lt;/b&gt;");
        assert_eq!(body_text("a\0<b>b</b>", false), "a<b>b</b>");
        assert_eq!(summary_text("title\0 & <tag>"), "title & <tag>");
    }
}

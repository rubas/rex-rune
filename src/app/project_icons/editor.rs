//! Choose a symbol or paste a local PNG. Nothing leaves this client.
use super::*;
use crate::app::{
    dialogs,
    panel::PanelKind,
    settings_kit::{button, on_return, unavailable},
    widgets::Pill,
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use rex_rune::settings::ProjectMark;
use rune::{Cursor, Pixels, Tx, col, row, text};
use std::sync::Arc;

const CELL: f32 = 44.;
const SIDE: u32 = 64;
const BYTES: usize = (SIDE * SIDE * 4) as usize;

#[derive(Clone, Debug, Default)]
pub struct Editor {
    project: String,
    choice: Option<ProjectArt>,
    preview: Option<Pixels>,
    reading: Option<Arc<()>>,
    error: Option<&'static str>,
}

impl Editor {
    fn symbol(&self, initial: bool) -> Symbol {
        self.choice
            .as_ref()
            .and_then(Symbol::read)
            .unwrap_or_else(|| Symbol::generate(&self.project, initial))
    }
    fn choose(&mut self, choice: Option<ProjectArt>) {
        self.preview = match &choice {
            Some(ProjectArt::Logo(data)) => pixels(data),
            _ => None,
        };
        self.choice = choice;
        self.reading = None;
        self.error = None;
    }
}

pub fn editable_mark(s: &Workspace, key: &str, size: f32) -> El {
    let project = basename(key).to_owned();
    let label = format!("Change icon for {}", key.trim_end_matches(':'));
    render(s, key, size, s.by_state())
        .role("button")
        .label(label.clone())
        .help(label)
        .radius(5.)
        .hover(tint(0.08))
        .cursor(Cursor::Pointer)
        .preserve_focus_on_press(true)
        .tab_index(-1)
        .on_press(move |s: &mut Workspace| {
            let mut editor = Editor {
                project: project.clone(),
                ..Editor::default()
            };
            editor.choose(override_for(s, &project).map(|m| m.art.clone()));
            s.open_panel(
                PanelKind::ProjectIcon(Box::new(editor)),
                "Project icon",
                &[],
            );
        })
}

fn editor(s: &mut Workspace) -> Option<&mut Editor> {
    match &mut s.panel.as_mut()?.kind {
        PanelKind::ProjectIcon(e) => Some(e),
        _ => None,
    }
}

fn save(s: &mut Workspace, tx: &mut Tx) {
    let Some(e) = editor(s) else { return };
    if e.reading.is_some() {
        return;
    }
    let project = e.project.to_ascii_lowercase();
    let choice = e.choice.take();
    s.settings
        .project_marks
        .retain(|m| !m.project.eq_ignore_ascii_case(&project));
    if let Some(art) = choice {
        s.settings.project_marks.push(ProjectMark { project, art });
    }
    s.project_logos.get_mut().clear();
    s.close_panel(tx);
    s.save();
}

pub(super) fn pixels(data: &str) -> Option<Pixels> {
    let mut bytes = vec![0; BYTES];
    let len = STANDARD.decode_slice(data, &mut bytes).ok()?;
    (len == BYTES).then(|| Pixels::from_shared(SIDE, SIDE, bytes.into()))
}

fn thumbnail(png: &[u8]) -> Result<String, &'static str> {
    let mut reader =
        image::ImageReader::with_format(std::io::Cursor::new(png), image::ImageFormat::Png);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(64 << 20);
    reader.limits(limits);
    let image = reader
        .decode()
        .map_err(|_| "Choose a smaller PNG and try again.")?;
    let thumb = image.thumbnail(SIDE, SIDE).into_rgba8();
    let mut canvas = image::RgbaImage::new(SIDE, SIDE);
    image::imageops::replace(
        &mut canvas,
        &thumb,
        ((SIDE - thumb.width()) / 2).into(),
        ((SIDE - thumb.height()) / 2).into(),
    );
    Ok(STANDARD.encode(canvas.as_raw()))
}

// A clipboard reply or decode may outlive its dialog or a newer choice.
fn finish(pending: Option<&mut Editor>, request: &Arc<()>, result: Result<String, &'static str>) {
    if let Some(e) = pending
        && e.reading
            .as_ref()
            .is_some_and(|id| Arc::ptr_eq(id, request))
    {
        e.reading = None;
        match result {
            Ok(data) => e.choose(Some(ProjectArt::Logo(data))),
            Err(message) => e.error = Some(message),
        }
    }
}

fn paste(s: &mut Workspace, tx: &mut Tx) {
    let Some(e) = editor(s) else { return };
    let id = Arc::new(());
    e.reading = Some(id.clone());
    e.error = None;
    tx.read_clipboard(move |s: &mut Workspace, content, _| {
        let Some(image) = content.image().cloned() else {
            finish(editor(s), &id, Err("Copy a PNG image first."));
            return;
        };
        let handle = s.handle.clone();
        let request = id.clone();
        if std::thread::Builder::new()
            .name("project-logo".into())
            .spawn(move || {
                let result = thumbnail(image.png());
                handle.update(move |s, _| finish(editor(s), &request, result));
            })
            .is_err()
        {
            finish(editor(s), &id, Err("Couldn't read the logo. Try again."));
        }
    });
}

fn choice(
    key: String,
    name: &str,
    selected: bool,
    body: El,
    change: impl Fn(&mut Symbol) + Copy + 'static,
) -> El {
    let action = move |s: &mut Workspace, _: &mut Tx| {
        let initial = s.by_state();
        if let Some(e) = editor(s) {
            let mut symbol = e.symbol(initial);
            change(&mut symbol);
            e.choose(Some(symbol.art()));
        }
    };
    let mut cell = el()
        .key(key)
        .role("button")
        .label(name.to_owned())
        .help(name.to_owned())
        .focusable(true)
        .focus_selected(selected)
        .focus_ring(1.5, -1.5, rgb(palette().focus_border))
        .size(CELL, CELL)
        .radius(8.)
        .cursor(Cursor::Pointer)
        .hover(tint(0.07))
        .center()
        .child(body)
        .on_press(action);
    if selected {
        let (bg, line) = selection(false);
        cell = cell.fill(bg).border(1.5, line);
    }
    on_return(cell, action)
}

pub fn dialog(s: &Workspace, e: &Editor, viewport: [f32; 2]) -> El {
    let symbol = e.symbol(s.by_state());
    let p = palette();
    let preview = match &e.preview {
        Some(pixels) => el().size(38., 38.).pixels(pixels),
        None => symbol.draw(&e.project, 38.),
    };
    let mut panel = col()
        .w(392_f32.min(viewport[0] - 24.))
        .padding(20.)
        .gap(12.)
        .child(
            row()
                .center_y()
                .gap(12.)
                .child(el().size(CELL, 38.).center().child(preview))
                .child(
                    col()
                        .grow(1.)
                        .min_w(0.)
                        .gap(2.)
                        .child(
                            text("Project icon")
                                .font(ui(12.))
                                .color(rgb(muted_on_popover())),
                        )
                        .child(
                            text(e.project.trim_end_matches(':').to_owned())
                                .font(strong(16.))
                                .truncate()
                                .color(rgb(ink())),
                        ),
                )
                .child(if e.reading.is_some() {
                    unavailable("logo-paste", "Reading…", "")
                } else {
                    button("logo-paste", "Paste logo", Pill::Neutral, paste)
                }),
        );
    if let Some(error) = e.error {
        panel = panel.child(text(error).font(ui(13.)).color(rgb(danger())));
    }
    panel = panel
        .child(
            row()
                .justify_center()
                .flex_wrap()
                .children(ICONS.iter().enumerate().map(|(i, icon)| {
                    let name = icon_name(icon);
                    choice(
                        format!("shape:{name}"),
                        name,
                        e.preview.is_none() && symbol.icon == Some(i),
                        Symbol {
                            icon: Some(i),
                            ..symbol
                        }
                        .draw(&e.project, 25.),
                        move |s| s.icon = Some(i),
                    )
                })),
        )
        .child(el().h(1.).fill(tint(0.12)))
        .child(
            row()
                .justify_center()
                .children(COLORS.iter().enumerate().map(|(hue, (name, _, _))| {
                    let color = Symbol { hue, ..symbol }.color(p.surface_rail, p.dark);
                    choice(
                        format!("hue:{name}"),
                        name,
                        e.preview.is_none() && symbol.hue == hue,
                        el().size(20., 20.).radius(10.).fill(rgb(color)),
                        move |s| s.hue = hue,
                    )
                })),
        )
        .child(
            row()
                .gap(8.)
                .center_y()
                .child(button("icon-reset", "Reset", Pill::Neutral, |s, _| {
                    if let Some(e) = editor(s) {
                        e.choose(None)
                    }
                }))
                .child(el().grow(1.))
                .child(button("icon-cancel", "Cancel", Pill::Neutral, |s, tx| {
                    s.cancel_panel(tx)
                }))
                .child(if e.reading.is_some() {
                    unavailable("icon-save", "Save", "")
                } else {
                    button("icon-save", "Save", Pill::Primary, save)
                }),
        );
    dialogs::modal_frame(s, panel)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::ImageEncoder;

    #[test]
    fn logo_has_a_fixed_size_and_keeps_its_proportions() {
        let mut png = Vec::new();
        image::codecs::png::PngEncoder::new(&mut png)
            .write_image(
                &vec![255; 128 * 64 * 4],
                128,
                64,
                image::ExtendedColorType::Rgba8,
            )
            .unwrap();
        let data = thumbnail(&png).unwrap();
        let rgba = STANDARD.decode(&data).unwrap();
        assert_eq!(rgba.len(), BYTES);
        assert!(rgba[..BYTES / 4].iter().all(|v| *v == 0));
        assert!(rgba[BYTES / 4..BYTES * 3 / 4].iter().all(|v| *v == 255));
        assert!(rgba[BYTES * 3 / 4..].iter().all(|v| *v == 0));
        assert!(pixels(&data).is_some());
        assert!(pixels("invalid").is_none());
        assert!(thumbnail(b"invalid").is_err());
    }

    #[test]
    fn paste_results_can_only_change_their_pending_choice() {
        for current_first in [true, false] {
            for reset in [true, false] {
                let current = Arc::new(());
                let stale = Arc::new(());
                let mut e = Editor {
                    reading: Some(current.clone()),
                    ..Editor::default()
                };
                if reset {
                    e.choose(None)
                }
                if !current_first {
                    finish(Some(&mut e), &stale, Err("stale"));
                }
                finish(Some(&mut e), &current, Ok("logo".into()));
                if current_first {
                    finish(Some(&mut e), &stale, Err("stale"));
                }
                assert!(e.error.is_none());
                assert_eq!(e.choice, (!reset).then(|| ProjectArt::Logo("logo".into())));
                assert!(e.reading.is_none());
            }
        }
    }
}

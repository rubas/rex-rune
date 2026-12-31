//! The pictures that go along with a task: pasted into its field or dropped on the card.
use super::*;
use crate::app::{question_card::picture, upload::preferred_image_mime};
use rune::{ClipboardContent, Pixels};

/// How high they are in the card, and how narrow and wide they can be.
pub(super) const HEIGHT: f32 = 64.;
const WIDTHS: [f32; 2] = [44., 144.];
/// Pixels a point.
const SHARP: f32 = 2.;
const UNREADABLE: &str = "Couldn’t open that as a picture. PNG, JPEG and WebP work.";

pub(super) struct Image {
    pub id: u64,
    bytes: Vec<u8>,
    extension: &'static str,
    pub small: Pixels,
}

impl Image {
    fn new(id: u64, bytes: Vec<u8>) -> Option<Self> {
        let widths = WIDTHS.map(|width| (width * SHARP) as u32);
        let (small, extension) = picture::small(&bytes, (HEIGHT * SHARP) as u32, widths)?;
        Some(Self {
            id,
            bytes,
            extension,
            small,
        })
    }

    pub fn width(&self) -> f32 {
        self.small.size().0 as f32 / SHARP
    }

    pub fn file(&self) -> (&'static str, &[u8]) {
        (self.extension, &self.bytes)
    }
}

pub(super) fn is_image(path: &Path) -> bool {
    let extension = path.extension().and_then(|e| e.to_str());
    let known = ["png", "jpg", "jpeg", "webp"];
    extension.is_some_and(|e| known.iter().any(|known| e.eq_ignore_ascii_case(known)))
}

impl Workspace {
    fn task_reads(&mut self) -> Option<u64> {
        if let Some(panel) = &mut self.panel {
            panel.error = None;
        }
        let c = self.voice_task.composer.as_mut()?;
        self.voice_task.reads += 1;
        c.reads.push(self.voice_task.reads);
        c.reads.last().copied()
    }

    /// False once the card that asked is closed.
    fn task_waits_for(&self, read: u64) -> bool {
        let composer = self.voice_task.composer.as_ref();
        composer.is_some_and(|c| c.reads.contains(&read))
    }

    /// Copied picture files go along, else text goes into the field, else a picture goes along.
    pub(in crate::app) fn paste_into_task(&mut self, tx: &mut Tx) {
        let Some(read) = self.task_reads() else {
            return;
        };
        tx.read_clipboard(move |s: &mut Workspace, content, tx| {
            if s.task_waits_for(read) {
                s.task_pasted(read, content, tx);
            }
        });
    }

    fn task_pasted(&mut self, read: u64, content: &ClipboardContent, tx: &mut Tx) {
        let files = content.files().iter().filter(|f| is_image(f));
        let files: Vec<_> = files.cloned().collect();
        let types = content.offered_types();
        if !files.is_empty() {
            self.read_task_files(read, files);
        } else if !content.text().is_empty() {
            self.edit_input(0).paste(content.text());
            self.typed_into_task();
            self.task_has_read(read, tx);
        } else if let Some(image) = content.image() {
            let png = image.png().to_vec();
            self.add_task_images(read, move || vec![Some(png)]);
        } else if let Some((mime, _)) = preferred_image_mime(types) {
            tx.read_clipboard_format(mime.to_owned(), move |s: &mut Workspace, bytes, _| {
                s.add_task_images(read, move || vec![bytes]);
            });
        } else if types.iter().any(|mime| mime == "image/png") {
            // Rune refused it.
            self.add_task_images(read, || vec![None]);
        } else {
            self.task_has_read(read, tx);
        }
    }

    pub(super) fn drop_on_task(&mut self, files: &[PathBuf]) {
        if let Some(read) = self.task_reads() {
            self.read_task_files(read, files.to_vec());
        }
    }

    fn read_task_files(&mut self, read: u64, files: Vec<PathBuf>) {
        self.add_task_images(read, move || {
            files.iter().map(|file| std::fs::read(file).ok()).collect()
        });
    }

    /// Reads and shrinks them beside the window.
    fn add_task_images(
        &mut self,
        read: u64,
        load: impl FnOnce() -> Vec<Option<Vec<u8>>> + Send + 'static,
    ) {
        let handle = self.handle.clone();
        std::thread::spawn(move || {
            let loaded = load().into_iter().enumerate();
            let images: Vec<_> = loaded
                .map(|(i, bytes)| Image::new(read << 32 | i as u64, bytes?))
                .collect();
            handle.update(move |s: &mut Workspace, tx| {
                if !s.task_waits_for(read) {
                    return;
                }
                let failed = images.iter().any(Option::is_none);
                if let Some(c) = &mut s.voice_task.composer {
                    c.images.extend(images.into_iter().flatten());
                    // A small one can overtake a large one that he added before.
                    c.images.sort_by_key(|image| image.id);
                    // He has to see that one is missing.
                    c.sends &= !failed;
                }
                if failed {
                    s.say_in_dialog(UNREADABLE.into());
                }
                s.task_has_read(read, tx);
            });
        });
    }

    /// Enter right after a paste sends once everything is there.
    fn task_has_read(&mut self, read: u64, tx: &mut Tx) {
        if let Some(c) = &mut self.voice_task.composer {
            c.reads.retain(|one| *one != read);
            if c.reads.is_empty() && std::mem::take(&mut c.sends) {
                self.send_task(tx);
            }
        }
    }

    #[cfg(all(test, target_os = "linux"))]
    pub(in crate::app) fn show_task_images(&mut self, images: Vec<Vec<u8>>) {
        let images = images.into_iter().enumerate();
        let images = images.map(|(i, bytes)| Image::new(i as u64, bytes).unwrap());
        self.voice_task.composer.as_mut().unwrap().images = images.collect();
    }

    pub(super) fn remove_task_image(&mut self, id: u64) {
        if let Some(c) = &mut self.voice_task.composer {
            c.images.retain(|image| image.id != id);
        }
    }
}

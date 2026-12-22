//! Ghostty owns Kitty parsing, storage and placement. Frames own bounded pixel
//! snapshots so the UI never borrows data that terminal writes can invalidate.
use anyhow::{Result, ensure};
use ghostty_vt::{
    Terminal,
    alloc::Allocator,
    kitty::graphics::{self, DecodePng, DecodedImage, ImageFormat, RustPngDecoder},
    render::{ImageIterator, ImagePlacement, Snapshot},
};
use std::{collections::HashMap, sync::Arc};

pub const IMAGE_LIMIT: u64 = 64 * 1024 * 1024;

/// Watches the output a terminal is fed for a Kitty image sent in chunks. Ghostty deletes
/// an image, placements included, when a new transmission under its id begins, and adds
/// the new one only when the last chunk finishes. A frame drawn in between shows no image,
/// so a program that replaces a large image every frame would blank the pane each time.
#[derive(Default)]
pub struct ChunkedLoad {
    /// How much of `ESC _ G` the output last ended in.
    matched: u8,
    /// Active graphics command phase.
    phase: ChunkPhase,
    /// Whether a chunked transmission is open (including through the final chunk's
    /// payload and `ESC \` terminator).
    open: bool,
    /// Monotonic id incremented each time a new chunked transmission opens.
    generation: u64,
}

#[derive(Default)]
enum ChunkPhase {
    #[default]
    Idle,
    /// Reading control data up to `;`, `ESC`, `CAN`, or `SUB`.
    Control(Vec<u8>),
    /// Reading payload bytes of an open chunked transmission until `ESC \` or `CAN`/`SUB`.
    /// `closing` is true once a command without `m=1` began, so `ESC \` clears `open`.
    Payload { closing: bool, saw_esc: bool },
}

impl ChunkedLoad {
    /// Longest control data read; a real command's keys fit well within this.
    const CONTROL_LIMIT: usize = 256;

    /// Whether a chunked transmission has begun and its last chunk has not finished.
    pub fn open(&self) -> bool {
        self.open
    }

    /// Monotonic id of the latest chunked transmission that opened.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Forget any transmission, as a newly restored terminal has none in progress.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    fn finish_control(&mut self, control: &[u8]) {
        if more_chunks(control) {
            if !self.open {
                self.generation = self.generation.wrapping_add(1);
            }
            self.open = true;
            self.phase = ChunkPhase::Payload {
                closing: false,
                saw_esc: false,
            };
        } else if self.open {
            // Keep holding until the final chunk's APC terminator arrives so Ghostty
            // has installed the replacement image before rendering resumes.
            self.phase = ChunkPhase::Payload {
                closing: true,
                saw_esc: false,
            };
        } else {
            self.phase = ChunkPhase::Idle;
        }
    }

    pub fn feed(&mut self, bytes: &[u8]) {
        let mut rest = bytes;
        while !rest.is_empty() {
            match std::mem::take(&mut self.phase) {
                ChunkPhase::Control(mut control) => {
                    match rest
                        .iter()
                        .position(|&b| matches!(b, b';' | 0x1b | 0x18 | 0x1a))
                    {
                        Some(end) => {
                            let delimiter = rest[end];
                            if matches!(delimiter, 0x18 | 0x1a) {
                                // CAN/SUB cancels the active control sequence.
                                self.open = false;
                                self.matched = 0;
                                rest = &rest[end + 1..];
                                continue;
                            }
                            if control.len().saturating_add(end) <= Self::CONTROL_LIMIT {
                                control.extend_from_slice(&rest[..end]);
                                self.finish_control(&control);
                            } else {
                                // Fail open if control data exceeds the bound.
                                self.open = false;
                            }
                            self.matched = 0;
                            // Leave ESC in `rest` so `ESC \` ends cleanly (including a
                            // closing command with no `;`) while a bare `ESC _ G`
                            // interrupting a malformed command is still parsed.
                            rest = if delimiter == 0x1b {
                                &rest[end..]
                            } else {
                                &rest[end + 1..]
                            };
                        }
                        None => {
                            if control.len().saturating_add(rest.len()) > Self::CONTROL_LIMIT {
                                self.open = false;
                                self.matched = 0;
                            } else {
                                control.extend_from_slice(rest);
                                self.phase = ChunkPhase::Control(control);
                            }
                            return;
                        }
                    }
                }
                ChunkPhase::Payload { closing, saw_esc } => {
                    if saw_esc {
                        let byte = rest[0];
                        rest = &rest[1..];
                        match byte {
                            b'\\' => {
                                if closing {
                                    self.open = false;
                                }
                                self.matched = 0;
                            }
                            0x1b => {
                                self.phase = ChunkPhase::Payload {
                                    closing,
                                    saw_esc: true,
                                };
                            }
                            b'_' => {
                                self.matched = 2;
                            }
                            0x18 | 0x1a => {
                                self.open = false;
                                self.matched = 0;
                            }
                            _ => {
                                self.phase = ChunkPhase::Payload {
                                    closing,
                                    saw_esc: false,
                                };
                            }
                        }
                        continue;
                    }
                    match rest.iter().position(|&b| matches!(b, 0x1b | 0x18 | 0x1a)) {
                        Some(at) => {
                            if rest[at] == 0x1b {
                                self.phase = ChunkPhase::Payload {
                                    closing,
                                    saw_esc: true,
                                };
                            } else {
                                // CAN/SUB cancels the active chunked transmission.
                                self.open = false;
                                self.matched = 0;
                            }
                            rest = &rest[at + 1..];
                        }
                        None => {
                            self.phase = ChunkPhase::Payload {
                                closing,
                                saw_esc: false,
                            };
                            return;
                        }
                    }
                }
                ChunkPhase::Idle => {
                    if self.matched == 0 {
                        match rest.iter().position(|&b| b == 0x1b) {
                            Some(at) => {
                                self.matched = 1;
                                rest = &rest[at + 1..];
                            }
                            None => return,
                        }
                        continue;
                    }
                    let byte = rest[0];
                    rest = &rest[1..];
                    self.matched = match (self.matched, byte) {
                        (_, 0x1b) => 1,
                        (1, b'_') => 2,
                        (2, b'G') => {
                            self.phase = ChunkPhase::Control(Vec::new());
                            0
                        }
                        _ => 0,
                    };
                }
            }
        }
    }
}

/// Whether a graphics command's control data says more chunks follow (`m=1`).
/// When `m=` is repeated, the last value wins.
fn more_chunks(control: &[u8]) -> bool {
    control
        .split(|&b| b == b',')
        .rev()
        .find_map(|pair| pair.strip_prefix(b"m="))
        .is_some_and(|value| value == b"1")
}

#[derive(Clone, Debug)]
pub struct ImagePixels {
    pub screen: i32,
    pub id: u32,
    pub generation: u64,
    pub width: u32,
    pub height: u32,
    pub rgba: Arc<[u8]>,
}
#[derive(Clone, Debug)]
pub struct Image {
    pub placement: ImagePlacement,
    pub pixels: Arc<ImagePixels>,
}

#[derive(Default)]
struct BoundedPng(RustPngDecoder);
impl DecodePng for BoundedPng {
    fn decode_png(&mut self, alloc: &Allocator, data: &[u8]) -> Option<DecodedImage> {
        // Bound allocation before the decoder creates its output buffer, not after it.
        png_allocation_size(data)?;
        self.0.decode_png(alloc, data)
    }
}

fn png_allocation_size(data: &[u8]) -> Option<usize> {
    if data.len() < 24 || &data[..8] != b"\x89PNG\r\n\x1a\n" || &data[12..16] != b"IHDR" {
        return None;
    }
    let width = u32::from_be_bytes(data[16..20].try_into().ok()?);
    let height = u32::from_be_bytes(data[20..24].try_into().ok()?);
    let bytes = u64::from(width)
        .checked_mul(u64::from(height))?
        .checked_mul(4)?;
    (width > 0 && height > 0 && bytes <= IMAGE_LIMIT).then_some(bytes as usize)
}

pub fn install_decoder() -> Result<()> {
    graphics::set_png_decoder(Some(Box::<BoundedPng>::default()))?;
    Ok(())
}

pub fn configure(terminal: &mut Terminal) -> Result<()> {
    terminal.set_kitty_image_storage_limit(IMAGE_LIMIT)?;
    // A server's file paths are not this client's paths. Never let remote terminal
    // output read or unlink local files or shared memory through Kitty's file media.
    terminal.set_kitty_image_from_file_allowed(false)?;
    terminal.set_kitty_image_temp_directory(None)?;
    terminal.set_kitty_image_from_shared_mem_allowed(false)?;
    Ok(())
}

pub struct Images {
    iterator: ImageIterator,
    cache: HashMap<(i32, u32, u64), Arc<ImagePixels>>,
}
impl Images {
    pub fn new() -> Result<Self> {
        Ok(Self {
            iterator: ImageIterator::new()?,
            cache: HashMap::new(),
        })
    }
    pub fn frame(&mut self, terminal: &Terminal, snapshot: &Snapshot<'_>) -> Result<Vec<Image>> {
        let placements = self.iterator.placements(snapshot)?;
        if placements.is_empty() {
            self.cache.clear();
            return Ok(Vec::new());
        }
        let screen = terminal.active_screen()? as i32;
        let storage = terminal.kitty_graphics()?;
        let mut next = HashMap::with_capacity(placements.len());
        let mut result = Vec::with_capacity(placements.len());
        for placement in placements {
            if placement.size.contains(&0) || placement.source[2..].contains(&0) {
                continue;
            }
            let Some(image) = storage.image(placement.image_id) else {
                continue;
            };
            let key = (screen, placement.image_id, placement.generation);
            let pixels = if let Some(pixels) = next.get(&key).or_else(|| self.cache.get(&key)) {
                Arc::clone(pixels)
            } else {
                let (width, height) = (image.width()?, image.height()?);
                let size = u64::from(width) * u64::from(height);
                ensure!(
                    size > 0 && size <= IMAGE_LIMIT / 4,
                    "Kitty image exceeds the pixel limit"
                );
                let data = image.data()?;
                let channels = match image.format()? {
                    ImageFormat::Rgba => 4,
                    ImageFormat::Rgb => 3,
                    ImageFormat::GrayAlpha => 2,
                    ImageFormat::Gray => 1,
                    _ => continue,
                };
                ensure!(
                    data.len() as u64 == size * channels,
                    "Invalid Kitty image pixel length"
                );
                let rgba: Arc<[u8]> = match channels {
                    4 => Arc::from(data),
                    _ => {
                        let mut rgba = Vec::with_capacity(size as usize * 4);
                        for pixel in data.chunks_exact(channels as usize) {
                            match channels {
                                3 => rgba.extend_from_slice(&[pixel[0], pixel[1], pixel[2], 255]),
                                2 => rgba
                                    .extend_from_slice(&[pixel[0], pixel[0], pixel[0], pixel[1]]),
                                _ => rgba.extend_from_slice(&[pixel[0], pixel[0], pixel[0], 255]),
                            }
                        }
                        rgba.into()
                    }
                };
                Arc::new(ImagePixels {
                    screen,
                    id: key.1,
                    generation: key.2,
                    width,
                    height,
                    rgba,
                })
            };
            next.insert(key, Arc::clone(&pixels));
            result.push(Image { placement, pixels });
        }
        self.cache = next;
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terminal::{Renderer, TerminalStream};
    use base64::{Engine, engine::general_purpose::STANDARD};

    fn terminal() -> Terminal {
        assert!(ghostty_vt::build_info::supports_kitty_graphics().unwrap());
        let mut terminal = Terminal::new(ghostty_vt::TerminalOptions {
            cols: 20,
            rows: 10,
            ..Default::default()
        })
        .unwrap();
        terminal.resize(20, 10, 8, 16).unwrap();
        configure(&mut terminal).unwrap();
        terminal
    }
    fn red() -> Vec<u8> {
        format!(
            "\x1b_Ga=T,f=32,s=2,v=2,c=4,r=2,i=42,q=2;{}\x1b\\",
            STANDARD.encode([255, 0, 0, 255].repeat(4))
        )
        .into_bytes()
    }
    #[test]
    fn live_rgba_and_snapshot_images_retain_pixels_placement_and_deletion() {
        let terminal = terminal();
        let initial = ghostty_vt::snapshot::encode(&terminal).unwrap();
        let mut stream = TerminalStream::new(1);
        stream.feed(&initial).unwrap();
        for byte in red() {
            stream.feed(&[byte]).unwrap();
        }
        let mut renderer = Renderer::new().unwrap();
        let frame = renderer.frame(stream.terminal.as_ref().unwrap()).unwrap();
        assert_eq!(frame.images.len(), 1);
        let image = &frame.images[0];
        assert_eq!(image.pixels.rgba.as_ref(), [255, 0, 0, 255].repeat(4));
        assert_eq!(image.placement.cell, [0, 0]);
        assert_eq!(image.placement.size, [32, 32]);
        assert_eq!(image.placement.source, [0, 0, 2, 2]);
        let second = renderer.frame(stream.terminal.as_ref().unwrap()).unwrap();
        assert!(Arc::ptr_eq(&image.pixels, &second.images[0].pixels));
        let snapshot = ghostty_vt::snapshot::encode(stream.terminal.as_ref().unwrap()).unwrap();
        let mut restored = TerminalStream::new(2);
        restored.feed(&snapshot).unwrap();
        // A fresh snapshot creates a new terminal instance. Match the data worker:
        // a render state caches one terminal's rows and must not cross instances.
        let mut restored_renderer = Renderer::new().unwrap();
        let frame = restored_renderer
            .frame(restored.terminal.as_ref().unwrap())
            .unwrap();
        assert_eq!(frame.images.len(), 1);
        assert_eq!(
            frame.images[0].pixels.rgba.as_ref(),
            [255, 0, 0, 255].repeat(4)
        );
        restored.feed(b"\x1b_Ga=d,d=A,q=2\x1b\\").unwrap();
        assert!(
            restored_renderer
                .frame(restored.terminal.as_ref().unwrap())
                .unwrap()
                .images
                .is_empty()
        );
        let terminal = restored.terminal.as_ref().unwrap();
        assert!(!terminal.is_kitty_image_from_file_allowed().unwrap());
        assert!(!terminal.is_kitty_image_from_temp_file_allowed().unwrap());
        assert!(!terminal.is_kitty_image_from_shared_mem_allowed().unwrap());
    }

    #[test]
    fn grayscale_and_rgb_png_decode_as_rgba() {
        for (encoded, expected) in [
            (
                "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAAAAAA6fptVAAAACklEQVR4nGNoAAAAggCBd81ytgAAAABJRU5ErkJggg==",
                [128, 128, 128, 255],
            ),
            (
                "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR4nGNocAAAAUMAwV/UlQ0AAAAASUVORK5CYII=",
                [128, 128, 128, 64],
            ),
            (
                "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGP4z8AAAAMBAQDJ/pLvAAAAAElFTkSuQmCC",
                [255, 0, 0, 255],
            ),
        ] {
            let mut terminal = terminal();
            install_decoder().unwrap();
            terminal
                .vt_write(format!("\x1b_Ga=T,f=100,c=1,r=1,i=42,q=2;{encoded}\x1b\\").as_bytes());
            let frame = Renderer::new().unwrap().frame(&terminal).unwrap();
            assert_eq!(frame.images.len(), 1, "PNG format was rejected");
            assert_eq!(frame.images[0].pixels.rgba.as_ref(), expected);
        }
    }

    #[test]
    fn png_dimensions_are_bounded_before_decoder_allocation() {
        let mut header = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        header.extend_from_slice(&u32::MAX.to_be_bytes());
        header.extend_from_slice(&u32::MAX.to_be_bytes());
        assert!(png_allocation_size(&header).is_none());
    }

    #[test]
    fn chunked_load_bounds_and_recovers_from_malformed_sequences() {
        let mut load = ChunkedLoad::default();
        assert!(!load.open());

        // Control data over CONTROL_LIMIT fails open without allocating past the bound,
        // both without a delimiter and with a trailing `;`.
        load.feed(b"\x1b_Ga=T,m=1;AAAA\x1b\\");
        assert!(load.open());
        let long_unterminated = [b"\x1b_G".as_slice(), &[b'a'; 300]].concat();
        load.feed(&long_unterminated);
        assert!(!load.open());
        assert!(matches!(load.phase, ChunkPhase::Idle));

        load.feed(b"\x1b_Gm=1;AAAA\x1b\\");
        assert!(load.open());
        let long_with_semi = [b"\x1b_G".as_slice(), &[b'a'; 300], b",m=1;AAAA\x1b\\"].concat();
        load.feed(&long_with_semi);
        assert!(!load.open());
        assert!(matches!(load.phase, ChunkPhase::Idle));

        // A bare ESC interrupting an unterminated command allows the next `ESC _ G` to close it.
        load.feed(b"\x1b_Gm=1\x1b_Gm=0;AA\x1b\\");
        assert!(!load.open());

        // Final chunk holds through its payload and `ESC \` terminator before closing.
        load.feed(b"\x1b_Gm=1;AAAA\x1b\\");
        assert!(load.open());
        load.feed(b"\x1b_Gm=0;");
        assert!(load.open(), "still open right after `;`");
        load.feed(b"AAAA");
        assert!(load.open(), "still open through payload");
        load.feed(b"\x1b");
        assert!(load.open(), "still open until `\\` completes ST");
        load.feed(b"\\");
        assert!(!load.open(), "closed once final chunk terminator completes");

        // Normal `ESC \` terminator after control data with no `;`.
        load.feed(b"\x1b_Ga=T,m=1\x1b\\");
        assert!(load.open());
        load.feed(b"\x1b_Ga=d,d=A\x1b\\");
        assert!(!load.open());

        // CAN/SUB aborts an active control sequence or payload and clears an open hold.
        load.feed(b"\x1b_Gm=1;AAAA\x1b\\");
        assert!(load.open());
        load.feed(b"\x1b_Gm=1\x18");
        assert!(!load.open());
        load.feed(b"\x1b_Gm=1;AAAA\x1b\\");
        assert!(load.open());
        load.feed(b"\x1b_Gm=1\x1a");
        assert!(!load.open());
        load.feed(b"\x1b_Gm=1;AA\x18");
        assert!(!load.open(), "CAN during m=1 payload clears open");
        load.feed(b"\x1b_Gm=1;AAAA\x1b\\");
        assert!(load.open());
        load.feed(b"\x1b_Gm=0;AA\x1a");
        assert!(!load.open(), "SUB during m=0 payload clears open");

        // Generation increments only when a new chunked transmission opens.
        let gen_before = load.generation();
        load.feed(b"\x1b_Gm=1;AAAA\x1b\\");
        let gen_after = load.generation();
        assert_eq!(gen_after, gen_before.wrapping_add(1));
        load.feed(b"\x1b_Gm=1;BBBB\x1b\\");
        assert_eq!(load.generation(), gen_after);
        load.feed(b"\x1b_Gm=0;CC\x1b\\");
        assert!(!load.open());
        assert_eq!(load.generation(), gen_after);

        // Repeated `m=` uses last value; prefixes and longer digits are ignored.
        load.feed(b"\x1b_Gm=1,m=0;AA\x1b\\");
        assert!(!load.open());
        load.feed(b"\x1b_Gm=0,m=1;AA\x1b\\");
        assert!(load.open());
        load.feed(b"\x1b_Gqm=1,m=10;AA\x1b\\");
        assert!(!load.open());

        // A non-chunked command closes an open hold, and reset clears partial state.
        load.feed(b"\x1b_Gm=1");
        load.reset();
        assert!(!load.open());
        assert!(matches!(load.phase, ChunkPhase::Idle));
        assert_eq!(load.matched, 0);
    }
}

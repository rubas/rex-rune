//! Photos and recordings come in parts, so that a connection that ends costs one part and not the
//! whole file. In between, a part leaves room for keys.
use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use std::fs::{self, File};

/// More than an hour of speech.
const MOST: u64 = 32 * 1024 * 1024;

/// The phone names a file by its content, so one that it sends again goes on where it stopped.
#[derive(Deserialize)]
pub struct Part {
    file: String,
    at: u64,
    /// Without any, the phone asks how much is here.
    #[serde(default)]
    bytes: String,
}

impl Part {
    /// Takes the part if it's the next one, and says how much of the file is here.
    pub fn take(self, folder: &Path) -> Result<()> {
        let size = self.add(folder)?;
        emit(json!({"got":self.file, "size":size}))
    }

    fn add(&self, folder: &Path) -> Result<u64> {
        ensure!(phone::is_id(&self.file), "invalid file");
        fs::create_dir_all(folder)?;
        let mut file = File::options()
            .create(true)
            .append(true)
            .open(folder.join(self.file.to_lowercase()))?;
        file.lock()?;
        let size = file.metadata()?.len();
        if self.at != size || self.bytes.is_empty() {
            return Ok(size);
        }
        let bytes = STANDARD.decode(&self.bytes)?;
        let whole = size + bytes.len() as u64;
        ensure!(whole <= MOST, "too large");
        file.write_all(&bytes)?;
        Ok(whole)
    }
}

pub fn folder() -> PathBuf {
    dirs::state().join("uploads")
}

/// What a message brings along: a file that came in parts, or all of it from an older app.
#[derive(Deserialize)]
#[serde(untagged)]
pub enum Content {
    Whole(String),
    Parts { file: String },
}

impl Content {
    pub fn read(&self, folder: &Path) -> Result<Vec<u8>> {
        Ok(match self {
            Self::Whole(data) => STANDARD.decode(data)?,
            Self::Parts { file } => {
                ensure!(phone::is_id(file), "invalid file");
                fs::read(folder.join(file.to_lowercase()))?
            }
        })
    }
}

#[test]
fn a_file_goes_on_where_it_stopped() {
    let dir = tempfile::tempdir().unwrap();
    let file = "0A1B2C3D-0000-4000-8000-000000000001".to_owned();
    let add = |at, bytes: &[u8]| {
        Part {
            file: file.clone(),
            at,
            bytes: STANDARD.encode(bytes),
        }
        .add(dir.path())
        .unwrap()
    };
    assert_eq!(add(0, b""), 0);
    assert_eq!(add(0, b"one "), 4);
    assert_eq!(add(0, b"one "), 4, "it came twice");
    assert_eq!(add(9, b"three"), 4, "one is missing");
    assert_eq!(add(4, b"two"), 7);
    let content = Content::Parts { file: file.clone() };
    assert_eq!(content.read(dir.path()).unwrap(), b"one two");
    let elsewhere = Content::Parts {
        file: "../../etc/passwd".into(),
    };
    assert!(elsewhere.read(dir.path()).is_err());
}

//! The icon a project has in the sidebar and the chooser.
use super::*;

/// Local project artwork, shared by checkouts on different hosts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectMark {
    pub project: String,
    pub art: ProjectArt,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProjectArt {
    Icon {
        name: String,
        hue: usize,
    },
    /// A base64-encoded square of 64 × 64 RGBA pixels. No file path or source metadata.
    Logo(String),
}

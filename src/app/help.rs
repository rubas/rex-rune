//! Rex help: this version's guide, opened in the desktop's browser.
use super::{
    about,
    panel::{Entry, Intent},
};
use serde_json::Value;

pub const ACTION: &str = "client.help";

/// The README of the commit this build is from, so the guide matches what is installed.
pub fn url() -> String {
    about::file_url("README.md")
}

/// Commands' row.
pub fn command() -> Entry {
    Entry::new(
        "Rex help",
        "",
        "",
        Intent::ClientAction(ACTION, Value::Null),
    )
}

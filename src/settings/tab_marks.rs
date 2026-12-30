//! Marks this client keeps on tabs: mutes, highlights and snoozes.
use super::*;

/// A tab this client mutes, highlights or snoozes.
pub type MarkedTab = MutedTab;

/// A quiet tab set aside until new activity or, optionally, a deadline.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnoozedTab {
    #[serde(flatten)]
    pub tab: MarkedTab,
    /// A wall clock time so the snooze survives sleep and a restart. Write null for
    /// activity so that choosing it in another window also replaces a timer on disk.
    pub until: Option<std::time::SystemTime>,
    /// When the server got the question that the person put off with the tab. The same one
    /// doesn't wake it, and a newer one does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub question: Option<String>,
}

pub(super) fn marked_identity(tab: &Value) -> Option<Value> {
    let field = |name| tab.get(name).filter(|v| v.is_string()).cloned();
    Some(Value::Array(vec![field("endpoint")?, field("window")?]))
}

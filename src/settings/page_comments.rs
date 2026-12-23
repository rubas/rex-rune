//! What the person wrote on a page and hasn't sent yet.
use super::*;

/// A comment on one part of a page or on a spot of a picture, kept until an answer takes it along
/// or its question is gone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageComment {
    /// The saved host's endpoint.
    pub endpoint: String,
    /// The pane that asked.
    pub block: String,
    /// The file of the page or the picture on that host.
    pub page: String,
    /// What it is on: the words there, or the spot.
    pub quote: String,
    /// On a picture: the spot from its top left, and its size, all in its own pixels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spot: Option<[u32; 4]>,
    pub text: String,
}

pub(super) fn comment_identity(comment: &Value) -> Option<Value> {
    let field = |name| comment.get(name).filter(|v| v.is_string()).cloned();
    Some(Value::Array(vec![
        field("endpoint")?,
        field("block")?,
        field("page")?,
        field("quote")?,
    ]))
}

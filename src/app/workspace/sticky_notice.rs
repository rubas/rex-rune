//! A notice that stays until it is dismissed, whatever its tone.
use super::*;

impl Workspace {
    /// Returns the notice's id, also when it already shows.
    pub(in crate::app) fn push_sticky_notice(&mut self, text: &str, tone: NoticeTone) -> u64 {
        // An error's notice stays, so this one is pushed as one and differs only in its colour.
        self.push_notice(text.into(), NoticeTone::Error);
        let pushed = self.notices.iter_mut().find(|n| n.text == text);
        let notice = pushed.expect("the newest notice stays");
        notice.tone = tone;
        notice.id
    }
}

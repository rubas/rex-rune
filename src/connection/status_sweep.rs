//! One pass, after selected-session restoration, over what a new connection has not been
//! told about each terminal: its program status for every session first, since that is what
//! can need the person, then its title and foreground process, which name it and say what
//! runs in which folder. Afterwards live `block_event`s keep all of it current for every
//! session, attached or not. Layout reads use Prefetch's detached slot; the host loop shares
//! its pace and never runs both slots at once.
use super::{Client, ControlState, Shared, activity, view_blocks};
use activity::BlockEvent;
use rexrs::api::{BlockMethod, terminal};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet};
use std::time::{Duration, Instant};
use tokio::sync::oneshot;

pub(super) enum Work {
    View(String),
    Read(String, String, Kind),
}

/// A read of one terminal. The selected session's reads ask for the same three, and a
/// connection asks each of a pane's reads once, whichever of the two asks first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Kind {
    Status,
    Title,
    Process,
}

impl Kind {
    pub(super) const ALL: [Self; 3] = [Self::Status, Self::Title, Self::Process];

    pub(super) fn method(self) -> &'static str {
        match self {
            Self::Status => terminal::ProgramStatus::NAME,
            Self::Title => terminal::Title::NAME,
            Self::Process => terminal::Process::NAME,
        }
    }
}

/// Scan the current inventory, not a frozen startup queue: new sessions and panes join in
/// server order. Attempt sets live for the whole connection, even after a failure/removal.
pub(super) fn next(shared: &Shared, state: &ControlState) -> Option<Work> {
    let model = shared.model.lock().expect("host model");
    // A session a live report arrived for goes first: still one read, through the same slot.
    if let Some(id) = state.urgent_views.iter().find(|id| {
        !state.viewed.contains(*id)
            && !model.views.contains_key(*id)
            && model.sessions.iter().any(|s| &s.session_id == *id)
    }) {
        return Some(Work::View(id.clone()));
    }
    // Names wait until every session's status has been asked for.
    let mut name = None;
    for session in &model.sessions {
        let id = &session.session_id;
        if let Some(view) = model.views.get(id) {
            for block in view_blocks(view) {
                if !state.asked(Kind::Status, &block) {
                    return Some(Work::Read(id.clone(), block, Kind::Status));
                }
                if name.is_none()
                    && let Some(kind) = [Kind::Title, Kind::Process]
                        .into_iter()
                        .find(|kind| !state.asked(*kind, &block))
                {
                    name = Some(Work::Read(id.clone(), block, kind));
                }
            }
        } else if !state.viewed.contains(id) {
            return Some(Work::View(id.clone()));
        }
    }
    name
}

/// Whether `work` reads activity, which the Activity list says it is doing until every
/// layout and status is in. Names are not activity.
pub(super) fn reads_activity(work: &Work) -> bool {
    matches!(work, Work::View(_) | Work::Read(_, _, Kind::Status))
}

pub(super) fn coverage(shared: &Shared, state: &ControlState, reading: bool, naming: bool) {
    let incomplete = {
        let m = shared.model.lock().expect("host model");
        m.sessions.iter().any(|s| match m.views.get(&s.session_id) {
            Some(view) => view_blocks(view).any(|b| state.status_failed.contains(&b)),
            None => state.viewed.contains(&s.session_id),
        })
    };
    let changed = {
        let m = shared.model.lock().expect("host model");
        m.activity_reading != reading
            || m.activity_incomplete != incomplete
            || m.names_reading != naming
    };
    if changed {
        shared.update(|m| {
            m.activity_reading = reading;
            m.activity_incomplete = incomplete;
            m.names_reading = naming;
        });
    }
}

/// Apply a background read's answer. A failed title or process read leaves the pane as live
/// reports describe it: a name is not worth a warning or a retry.
pub(super) fn record(shared: &Shared, state: &mut ControlState, answer: Answer) {
    let Answer {
        session,
        block,
        kind,
        reply,
        removed,
        overtaken,
    } = answer;
    let parse = match kind {
        Kind::Status => {
            return record_status(shared, state, &session, &block, reply, &removed);
        }
        Kind::Title => activity::parse_title,
        Kind::Process => activity::parse_process,
    };
    if let Some(reply) = reply.filter(|_| !overtaken) {
        shared.block_event(&session, block, parse(&reply));
    }
}

/// Apply a status read's reply, or its failure (`None`), except the records in `removed`.
pub(super) fn record_status(
    shared: &Shared,
    state: &mut ControlState,
    session: &str,
    block: &str,
    reply: Option<Value>,
    removed: &HashSet<String>,
) {
    let Some(reply) = reply else {
        state.status_failed.insert(block.into());
        return;
    };
    let mut records = activity::parse_status(&reply);
    // Removed live while this read was out: the reply is older than the removal.
    records.retain(|(id, _)| !removed.contains(id));
    // Most panes report nothing: don't wake the app to tell it so.
    {
        let mut model = shared.model.lock().expect("host model");
        if records.is_empty() && !model.activity.contains_key(block) {
            // The pane had reported nothing, and that is now known: its first report
            // will be a state this client watched begin.
            model.status_read.insert(block.into());
            return;
        }
    }
    shared.update(|m| {
        if !m
            .views
            .get(session)
            .is_some_and(|v| view_blocks(v).any(|b| b == block))
        {
            return;
        }
        // Only now, with the reply about to be kept: a reply that is thrown away must
        // not count as having read the pane.
        m.status_read.insert(block.into());
        // Same snapshot semantics as the selected-session query. These are old reports,
        // not live news: no notification or unseen-Done receipt is invented here.
        let records = merge(m.activity.remove(block), records);
        if !records.is_empty() {
            m.activity.insert(block.into(), records);
        }
    });
}

/// A block's records after a status read. The read replaces what was known, except a
/// record that arrived live on this connection: that report is at least as new as the
/// read, and it is news. A background session's layout and status are read moments
/// apart, so without this a report made just after connecting could be overwritten as
/// old before the app had seen it, and its notification lost.
fn merge(
    known: Option<BTreeMap<String, activity::StatusRecord>>,
    read: Vec<(String, activity::StatusRecord)>,
) -> BTreeMap<String, activity::StatusRecord> {
    let mut records: BTreeMap<_, _> = read.into_iter().collect();
    records.extend(
        known
            .into_iter()
            .flatten()
            .filter(|(_, record)| record.live),
    );
    records
}

/// Background reads in flight at once, layout reads included (at most one of those).
/// More than one shortens the pass on a slow link, where each read waits a round trip;
/// starts stay paced, and the host loop's other work still comes first.
pub(super) const IN_FLIGHT: usize = 3;

/// What a read brought back, and what arrived live for its pane while it was out.
#[derive(Debug, PartialEq)]
pub(super) struct Answer {
    pub session: String,
    pub block: String,
    pub kind: Kind,
    /// The reply's payload; none for an error, a timeout or a lost connection.
    pub reply: Option<Value>,
    /// Status records removed live meanwhile: the reply is older than their removal.
    removed: HashSet<String>,
    /// A report of the same kind arrived live meanwhile, and it is at least as new.
    overtaken: bool,
}

#[derive(Default)]
pub(super) struct Reader {
    reads: Vec<Read>,
}

struct Read {
    session: String,
    block: String,
    kind: Kind,
    removed: HashSet<String>,
    overtaken: bool,
    reply: oneshot::Receiver<String>,
    deadline: std::pin::Pin<Box<tokio::time::Sleep>>,
}
impl Reader {
    pub fn in_flight(&self) -> usize {
        self.reads.len()
    }

    /// Status reads out: activity is still being read while any is.
    pub fn statuses_in_flight(&self) -> bool {
        self.reads.iter().any(|read| read.kind == Kind::Status)
    }

    /// Title or process reads out.
    pub fn names_in_flight(&self) -> bool {
        self.reads.iter().any(|read| read.kind != Kind::Status)
    }

    pub(super) fn cancel_block(&mut self, block: &str) {
        self.reads.retain(|read| read.block != block);
    }

    pub(super) fn cancel_session(&mut self, session: &str) {
        self.reads.retain(|read| read.session != session);
    }

    /// A live report for `block`, handled before any reply still out for it. A detached
    /// reply is handed over while the socket is read, so an event that arrived right behind
    /// it can be handled first: the reply must not undo that event.
    pub(super) fn live(&mut self, block: &str, event: &BlockEvent) {
        for read in self.reads.iter_mut().filter(|read| read.block == block) {
            match (read.kind, event) {
                (Kind::Status, BlockEvent::StatusRemoved { ids }) => {
                    read.removed.extend(ids.iter().cloned());
                }
                (Kind::Title, BlockEvent::Title { .. })
                | (Kind::Process, BlockEvent::Process { .. }) => read.overtaken = true,
                _ => {}
            }
        }
    }

    pub async fn start(
        &mut self,
        control: &mut Client,
        session: String,
        block: String,
        kind: Kind,
    ) -> rexrs::Result<()> {
        let reply = control
            .transport()
            .detach(
                kind.method(),
                json!({"session_id":session,"block_id":block,"args":{}}),
            )
            .await?;
        self.track(session, block, kind, reply);
        Ok(())
    }

    /// Follow a read that was sent, until it answers or runs out of time.
    pub(super) fn track(
        &mut self,
        session: String,
        block: String,
        kind: Kind,
        reply: oneshot::Receiver<String>,
    ) {
        self.reads.push(Read {
            session,
            block,
            kind,
            removed: HashSet::new(),
            overtaken: false,
            reply,
            deadline: Box::pin(tokio::time::sleep_until(tokio::time::Instant::from_std(
                Instant::now() + Duration::from_secs(8),
            ))),
        });
    }

    /// The first read to answer or to run out of time. Cancel-safe: a read is taken out
    /// only in the poll that returns it. The control socket keeps receiving in the host
    /// loop meanwhile.
    pub async fn finished(&mut self) -> Answer {
        use std::{future::Future, pin::Pin, task::Poll};
        if self.reads.is_empty() {
            return std::future::pending().await;
        }
        let (index, text) = std::future::poll_fn(|cx| {
            for (index, read) in self.reads.iter_mut().enumerate() {
                // The reply first: one that arrived is not lost to its deadline.
                if let Poll::Ready(reply) = Pin::new(&mut read.reply).poll(cx) {
                    return Poll::Ready((index, reply.ok()));
                }
                if read.deadline.as_mut().poll(cx).is_ready() {
                    return Poll::Ready((index, None));
                }
            }
            Poll::Pending
        })
        .await;
        let read = self.reads.remove(index);
        let reply = text
            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
            .filter(|v| v["error"].is_null() && v["payload"].is_object())
            .map(|mut v| v["payload"].take());
        Answer {
            session: read.session,
            block: read.block,
            kind: read.kind,
            reply,
            removed: read.removed,
            overtaken: read.overtaken,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use activity::{ProgramState, StatusRecord};

    fn record(state: ProgramState, live: bool) -> StatusRecord {
        StatusRecord {
            state,
            live,
            ..Default::default()
        }
    }

    fn far() -> std::pin::Pin<Box<tokio::time::Sleep>> {
        Box::pin(tokio::time::sleep_until(
            tokio::time::Instant::now() + Duration::from_secs(60),
        ))
    }

    fn read(session: &str, block: &str, kind: Kind, reply: oneshot::Receiver<String>) -> Read {
        Read {
            session: session.into(),
            block: block.into(),
            kind,
            removed: HashSet::new(),
            overtaken: false,
            reply,
            deadline: far(),
        }
    }

    fn of(answer: &Answer) -> (&str, &str, Kind, bool) {
        (
            answer.session.as_str(),
            answer.block.as_str(),
            answer.kind,
            answer.reply.is_some(),
        )
    }

    #[test]
    fn a_read_replaces_old_records_but_never_a_live_report() {
        let known = [
            ("agent".to_owned(), record(ProgramState::Blocked, true)),
            ("stale".to_owned(), record(ProgramState::Working, false)),
        ]
        .into_iter()
        .collect();
        let read = vec![
            // The server's answer for the live record is no newer than the report itself.
            ("agent".to_owned(), record(ProgramState::Working, false)),
            ("other".to_owned(), record(ProgramState::Error, false)),
        ];
        let merged = merge(Some(known), read);
        assert_eq!(
            merged.len(),
            2,
            "the old record the server no longer has is gone"
        );
        assert_eq!(merged["agent"].state, ProgramState::Blocked);
        assert!(
            merged["agent"].live,
            "still news for the app to notify about"
        );
        assert_eq!(merged["other"].state, ProgramState::Error);
        assert!(!merged["other"].live);
        // Nothing known: the read is taken as it is. Nothing read: only live reports stay.
        let read = vec![("a".to_owned(), record(ProgramState::Done, false))];
        assert_eq!(merge(None, read)["a"].state, ProgramState::Done);
        let live = [("a".to_owned(), record(ProgramState::Blocked, true))]
            .into_iter()
            .collect();
        assert_eq!(merge(Some(live), vec![]).len(), 1);
        let old = [("a".to_owned(), record(ProgramState::Blocked, false))]
            .into_iter()
            .collect();
        assert!(merge(Some(old), vec![]).is_empty());
    }

    #[tokio::test]
    async fn a_silent_read_expires_and_a_late_reply_has_no_receiver() {
        let (sender, reply) = oneshot::channel();
        let mut reader = Reader {
            reads: vec![Read {
                deadline: Box::pin(tokio::time::sleep_until(tokio::time::Instant::now())),
                ..read("s", "b", Kind::Title, reply)
            }],
        };
        assert_eq!(of(&reader.finished().await), ("s", "b", Kind::Title, false));
        assert_eq!(reader.in_flight(), 0);
        assert!(sender.send("late".into()).is_err());
    }

    #[tokio::test]
    async fn reads_finish_in_the_order_they_answer_and_each_once() {
        let mut senders = Vec::new();
        let mut reader = Reader::default();
        for (block, kind) in [
            ("a", Kind::Status),
            ("b", Kind::Title),
            ("c", Kind::Process),
        ] {
            let (sender, reply) = oneshot::channel();
            senders.push(sender);
            reader.reads.push(read("s", block, kind, reply));
        }
        // Nothing answered: waiting is cancel-safe and takes nothing out.
        assert!(
            tokio::time::timeout(Duration::from_millis(20), reader.finished())
                .await
                .is_err()
        );
        assert_eq!(reader.in_flight(), 3);
        let answer = |block: &str| {
            json!({"type":"response","id":"x","payload":{"records":[{"id":block,"state":"blocked"}]}})
                .to_string()
        };
        // The last one sent answers first, then the first; the middle one never does.
        let c = senders.pop().unwrap();
        c.send(answer("c")).unwrap();
        let done = reader.finished().await;
        assert_eq!(of(&done), ("s", "c", Kind::Process, true));
        assert_eq!(done.reply.unwrap()["records"][0]["id"], "c");
        senders.remove(0).send(answer("a")).unwrap();
        assert_eq!(reader.finished().await.block, "a");
        assert_eq!(reader.in_flight(), 1);
        assert!(!reader.statuses_in_flight());
        drop(senders);
        // Its sender gone (the connection's transport dropped it): a failed read.
        assert_eq!(of(&reader.finished().await), ("s", "b", Kind::Title, false));
        assert_eq!(reader.in_flight(), 0);
    }

    #[tokio::test]
    async fn cancel_block_and_session_drop_receivers_and_free_slots() {
        let (tx_a, rx_a) = oneshot::channel();
        let (tx_b, rx_b) = oneshot::channel();
        let (tx_c, rx_c) = oneshot::channel();
        let mut reader = Reader {
            reads: vec![
                read("s1", "b1", Kind::Status, rx_a),
                read("s1", "b2", Kind::Title, rx_b),
                read("s2", "b3", Kind::Status, rx_c),
            ],
        };
        assert_eq!(reader.in_flight(), 3);
        reader.cancel_block("b1");
        assert_eq!(reader.in_flight(), 2);
        assert!(tx_a.send("late".into()).is_err());

        reader.cancel_session("s1");
        assert_eq!(reader.in_flight(), 1);
        assert!(tx_b.send("late".into()).is_err());

        tx_c.send(
            json!({"type":"response","id":"x","payload":{"records":[{"id":"ok","state":"done"}]}})
                .to_string(),
        )
        .unwrap();
        let done = reader.finished().await;
        assert_eq!(of(&done), ("s2", "b3", Kind::Status, true));
        assert_eq!(done.reply.unwrap()["records"][0]["id"], "ok");
        assert_eq!(reader.in_flight(), 0);
    }

    #[tokio::test]
    async fn a_live_report_overtakes_only_its_own_panes_read_of_its_kind() {
        let mut senders = Vec::new();
        let mut reader = Reader::default();
        for (block, kind) in [
            ("a", Kind::Title),
            ("a", Kind::Process),
            ("a", Kind::Status),
            ("b", Kind::Title),
        ] {
            let (sender, reply) = oneshot::channel();
            senders.push(sender);
            reader.reads.push(read("s", block, kind, reply));
        }
        let title = BlockEvent::Title {
            text: "new".into(),
            owner: None,
        };
        reader.live("a", &title);
        reader.live("a", &BlockEvent::Bell);
        reader.live(
            "a",
            &BlockEvent::StatusRemoved {
                ids: vec!["x".into()],
            },
        );
        for sender in senders {
            sender
                .send(json!({"type":"response","id":"x","payload":{}}).to_string())
                .unwrap();
        }
        let mut answers = Vec::new();
        for _ in 0..4 {
            let answer = reader.finished().await;
            answers.push((
                answer.block.clone(),
                answer.kind,
                answer.overtaken,
                answer.removed.into_iter().collect::<Vec<_>>(),
            ));
        }
        answers.sort_by_key(|(block, kind, ..)| (block.clone(), format!("{kind:?}")));
        assert_eq!(
            answers,
            [
                ("a".into(), Kind::Process, false, vec![]),
                ("a".into(), Kind::Status, false, vec!["x".to_owned()]),
                ("a".into(), Kind::Title, true, vec![]),
                ("b".into(), Kind::Title, false, vec![]),
            ]
        );
    }
}

//! The text of a host's terminals, read for Find a terminal: what each one shows, as plain text,
//! with `com.superlogical.terminal.format`. A search reads each terminal once, a few at a time,
//! each as detached requests that never hold up keys, events or other requests; it can ask for
//! more terminals as they come, a new search replaces the reads of the one before, and the
//! connection's end drops them.
//!
//! `format` returns a terminal's text from its oldest line, so a terminal with more than
//! [`MAX_BYTES`] is read from where its newest [`MAX_BYTES`] start, with `blob_read`.
use super::{Client, Shared};
use crate::terminal_text::{MAX_BYTES, Text};
use rexrs::api::{
    BlockMethod,
    terminal::{BlobRead, BlobReadResponse, Format, FormatResponse},
};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    pin::Pin,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::oneshot;

/// Terminals read at once on one host: enough to keep its link busy, few enough that the
/// person's own requests aren't queued behind a search.
pub(super) const IN_FLIGHT: usize = 6;
/// The first part `format` returns: the whole text of most terminals.
const FIRST: usize = 64 * 1024;
/// The most one `blob_read` returns.
const PART: usize = 983_040;
/// How long one request of a read may take.
const STEP_TIMEOUT: Duration = Duration::from_secs(8);

/// What a host's terminals were found to show, for the search that asked.
#[derive(Clone, Debug, Default)]
pub struct Texts {
    /// The search these are for.
    pub id: u64,
    /// Each terminal read so far, by block.
    pub read: HashMap<String, Arc<Text>>,
    /// Terminals still being read.
    pub reading: HashSet<String>,
    /// Terminals that couldn't be read: closed meanwhile, too slow, or refused.
    pub failed: HashSet<String>,
}

/// Where one terminal's read stands.
#[derive(Debug, PartialEq)]
pub(super) enum Step {
    /// `format` is out.
    Format,
    /// `blob_read`s of format's result `id` are out, from `offset`: `text` holds what came so
    /// far, and `cut` says this part starts where a capped read does, maybe inside a character.
    Tail {
        id: u64,
        total: usize,
        offset: usize,
        text: String,
        cut: bool,
    },
}

/// What a read does after an answer.
#[derive(Debug, PartialEq)]
pub(super) enum Next {
    Ask(Step, &'static str, Value),
    Done(String),
    Failed,
}

/// The request that starts a read.
pub(super) fn first() -> (Step, &'static str, Value) {
    let args = Format::new()
        .format("text")
        .trim(true)
        .unwrap(true)
        .max_bytes(FIRST as i64);
    (
        Step::Format,
        Format::NAME,
        serde_json::to_value(args).unwrap_or_default(),
    )
}

fn tail(id: u64, total: usize, offset: usize, text: String, cut: bool) -> Next {
    let args = json!({"id": id, "offset": offset, "max_bytes": PART});
    let step = Step::Tail {
        id,
        total,
        offset,
        text,
        cut,
    };
    Next::Ask(step, BlobRead::NAME, args)
}

/// A read's next request, its text, or its end, given `step`'s answer (none: no answer).
pub(super) fn advance(step: Step, answer: Option<Value>) -> Next {
    let Some(answer) = answer else {
        return Next::Failed;
    };
    match step {
        Step::Format => {
            let Ok(reply) = serde_json::from_value::<FormatResponse>(answer) else {
                return Next::Failed;
            };
            let Some(id) = reply.id else {
                return Next::Done(reply.content);
            };
            let Some(total) = reply.total.and_then(|t| usize::try_from(t).ok()) else {
                return Next::Failed;
            };
            if total <= reply.content.len() {
                return Next::Done(reply.content);
            }
            if total <= MAX_BYTES {
                let offset = reply.content.len();
                tail(id, total, offset, reply.content, false)
            } else {
                tail(id, total, total - MAX_BYTES, String::new(), true)
            }
        }
        Step::Tail {
            id,
            total,
            offset,
            mut text,
            cut,
        } => {
            let Ok(part) = serde_json::from_value::<BlobReadResponse>(answer) else {
                return Next::Failed;
            };
            // Read from inside a character, each of its (at most 3) stray bytes comes as a
            // replacement character: three bytes of data for one of the result.
            const STRAY: char = '\u{FFFD}';
            let stray = match cut {
                true => part
                    .data
                    .chars()
                    .take(3)
                    .take_while(|c| *c == STRAY)
                    .count(),
                false => 0,
            };
            let read = part.data.len() - stray * (STRAY.len_utf8() - 1);
            // Every part must come from the same result, and move on through it.
            if part.id != id
                || usize::try_from(part.total).ok() != Some(total)
                || offset + read > total
                || (part.data.is_empty() && !part.eof)
            {
                return Next::Failed;
            }
            let offset = offset + read;
            // The cut line's end stays: whatever it holds, its whole line holds too.
            text.push_str(&part.data[stray * STRAY.len_utf8()..]);
            if !part.eof {
                return tail(id, total, offset, text, false);
            }
            if offset != total {
                return Next::Failed;
            }
            Next::Done(text)
        }
    }
}

struct Read {
    session: String,
    block: String,
    step: Step,
    reply: oneshot::Receiver<String>,
    deadline: Pin<Box<tokio::time::Sleep>>,
}

/// A read's request that answered, or ran out of time (no text).
pub(super) struct Answer {
    read: Read,
    text: Option<String>,
}

/// The reads of one search on one connection.
#[derive(Default)]
pub(super) struct Reader {
    id: u64,
    /// Every terminal the search asked for, read or not.
    asked: HashSet<String>,
    queue: VecDeque<(String, String)>,
    reads: Vec<Read>,
}

impl Reader {
    pub(super) fn in_flight(&self) -> usize {
        self.reads.len()
    }

    /// Read `blocks` for search `id` too, or in place of the search before it. A terminal is
    /// read once per search.
    pub(super) async fn start(
        &mut self,
        control: &mut Client,
        shared: &Shared,
        id: u64,
        blocks: Vec<(String, String)>,
    ) -> rexrs::Result<()> {
        let fresh = id != self.id;
        if fresh {
            *self = Self {
                id,
                ..Self::default()
            };
        }
        let blocks: Vec<_> = blocks
            .into_iter()
            .filter(|(_, block)| self.asked.insert(block.clone()))
            .collect();
        // One update, so nobody sees the new search with nothing left to read.
        shared.update(|m| {
            if fresh {
                m.texts = Texts {
                    id,
                    ..Texts::default()
                };
            }
            m.texts
                .reading
                .extend(blocks.iter().map(|(_, b)| b.clone()))
        });
        self.queue.extend(blocks);
        self.pump(control, shared).await
    }

    /// Drop the search's reads and what they found: its list closed.
    pub(super) fn stop(&mut self, shared: &Shared) {
        *self = Self::default();
        shared.update(|m| m.texts = Texts::default());
    }

    async fn pump(&mut self, control: &mut Client, shared: &Shared) -> rexrs::Result<()> {
        while self.reads.len() < IN_FLIGHT {
            let Some((session, block)) = self.queue.pop_front() else {
                break;
            };
            self.send(control, shared, session, block, first()).await?;
        }
        Ok(())
    }

    async fn send(
        &mut self,
        control: &mut Client,
        shared: &Shared,
        session: String,
        block: String,
        (step, method, args): (Step, &'static str, Value),
    ) -> rexrs::Result<()> {
        let payload = json!({"session_id": session, "block_id": block, "args": args});
        let method = shared.method_on(&block, method);
        let reply = control.transport().detach(&method, payload).await?;
        self.reads.push(Read {
            session,
            block,
            step,
            reply,
            deadline: Box::pin(tokio::time::sleep_until(tokio::time::Instant::from_std(
                Instant::now() + STEP_TIMEOUT,
            ))),
        });
        Ok(())
    }

    /// The first request to answer or run out of time. Cancel-safe: a read is taken out only
    /// in the poll that returns it.
    pub(super) async fn finished(&mut self) -> Answer {
        use std::{future::Future, task::Poll};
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
        Answer {
            read: self.reads.remove(index),
            text,
        }
    }

    /// Take an answer on: ask for the read's next part, or record its text or its failure,
    /// and start the next terminal's read.
    pub(super) async fn record(
        &mut self,
        control: &mut Client,
        shared: &Shared,
        answer: Answer,
    ) -> rexrs::Result<()> {
        let Answer { read, text } = answer;
        let id = self.id;
        let block = read.block.clone();
        let payload = text.and_then(|t| crate::transport::detached_result::<Value>(&t).ok());
        match advance(read.step, payload) {
            Next::Ask(step, method, args) => {
                let ask = (step, method, args);
                self.send(control, shared, read.session, read.block, ask)
                    .await?;
            }
            Next::Done(text) => {
                let text = Arc::new(Text::new(text));
                shared.update(|m| {
                    if m.texts.id == id && m.texts.reading.remove(&block) {
                        m.texts.read.insert(block, text);
                    }
                });
            }
            Next::Failed => shared.update(|m| {
                if m.texts.id == id && m.texts.reading.remove(&block) {
                    m.texts.failed.insert(block);
                }
            }),
        }
        self.pump(control, shared).await
    }
}

//! Search by topic: which terminals fit what someone typed, also when the words are others.
//! A command of the person's own answers that, so nothing here knows how it decides.
//!
//! Off unless `topic-search.json` beside the settings names the command. Each search runs it
//! once: it reads a [`Question`] as JSON on stdin and writes an [`Answer`] as JSON on stdout.
//! Both can get more fields later, so each side ignores what it doesn't know.
use crate::platform::group::Group;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    io::{Read, Write},
    path::Path,
    process::{Command, Stdio},
    time::Duration,
};

/// He still types while less than this passes between two keys.
const PAUSE: Duration = Duration::from_millis(if cfg!(test) { 40 } else { 150 });
/// A command that takes longer is stopped, and its search failed.
const DEADLINE: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 5 });
/// The most of an answer that is read.
const LONGEST: u64 = 1 << 20;

#[derive(Deserialize)]
struct Config {
    /// The program and its arguments, such as `["ssh", "server", "find-terminal"]`.
    command: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Question {
    pub search: String,
    pub terminals: Vec<Terminal>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Terminal {
    /// Names the terminal in the answer. It means nothing else.
    pub id: String,
    /// The Rex blocks of its panes, which their programs know as `REX_BLOCK`.
    pub blocks: Vec<String>,
    pub title: String,
    pub repo: String,
    pub machine: String,
    /// What its program said last, as far as the app knows.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Answer {
    /// Best first once it is read.
    pub terminals: Vec<Found>,
    /// A line the list shows under its rows, such as why the command didn't search.
    pub note: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Found {
    pub id: String,
    /// A higher one fits better.
    pub score: f64,
    /// A few words that show why it fits.
    pub reason: Option<String>,
}

/// What the command answered, or that it failed.
pub type Outcome = Result<Answer, ()>;

/// Runs the command on a thread of its own, one search at a time.
pub struct TopicSearch {
    asked: flume::Sender<(u64, Option<Question>)>,
    last: u64,
}

impl TopicSearch {
    /// Reads `topic-search.json` beside this settings file. `answered` runs on the search's
    /// thread, with the number that [`ask`](Self::ask) gave.
    pub fn start(
        settings: &Path,
        answered: impl Fn(u64, Outcome) + Send + 'static,
    ) -> Option<Self> {
        let path = settings.with_file_name("topic-search.json");
        let text = std::fs::read(&path).ok()?;
        let command = match serde_json::from_slice::<Config>(&text) {
            Ok(config) if !config.command.is_empty() => config.command,
            Ok(_) => {
                eprintln!("{} is ignored: its command is empty", path.display());
                return None;
            }
            Err(error) => {
                eprintln!("{} is ignored: {error}", path.display());
                return None;
            }
        };
        let (asked, questions) = flume::unbounded();
        std::thread::spawn(move || work(&command, &questions, answered));
        Some(Self { asked, last: 0 })
    }

    /// Asks this in place of the search before it, whose answer never comes.
    pub fn ask(&mut self, question: Question) -> u64 {
        self.last += 1;
        let _ = self.asked.send((self.last, Some(question)));
        self.last
    }

    /// Nobody waits for the last search anymore.
    pub fn stop(&mut self) {
        self.last += 1;
        let _ = self.asked.send((self.last, None));
    }
}

enum Next {
    Asked((u64, Option<Question>)),
    Wrote(Option<Vec<u8>>),
}

fn work(
    command: &[String],
    questions: &flume::Receiver<(u64, Option<Question>)>,
    answered: impl Fn(u64, Outcome),
) {
    let mut next = questions.recv();
    while let Ok((id, question)) = next {
        next = match questions.recv_timeout(PAUSE) {
            Ok(newer) => Ok(newer),
            Err(flume::RecvTimeoutError::Disconnected) => return,
            Err(flume::RecvTimeoutError::Timeout) => {
                let Some(question) = question else {
                    next = questions.recv();
                    continue;
                };
                let (running, output) = match run(command, &question) {
                    Ok(started) => started,
                    Err(error) => {
                        eprintln!("Search by topic can't run {}: {error}", command[0]);
                        answered(id, Err(()));
                        next = questions.recv();
                        continue;
                    }
                };
                let event = flume::Selector::new()
                    .recv(questions, |asked| asked.ok().map(Next::Asked))
                    .recv(&output, |wrote| Some(Next::Wrote(wrote.ok().flatten())))
                    .wait_timeout(DEADLINE);
                // Ends the command if it still runs.
                drop(running);
                match event {
                    Ok(Some(Next::Asked(newer))) => Ok(newer),
                    Ok(None) => return,
                    Ok(Some(Next::Wrote(wrote))) => {
                        answered(id, wrote.ok_or(()).and_then(|text| read(&text)));
                        questions.recv()
                    }
                    Err(_) => {
                        eprintln!("Search by topic took more than {} s", DEADLINE.as_secs());
                        answered(id, Err(()));
                        questions.recv()
                    }
                }
            }
        };
    }
}

/// Starts the command. What it writes comes all at once when it is done.
fn run(
    command: &[String],
    question: &Question,
) -> std::io::Result<(Group, flume::Receiver<Option<Vec<u8>>>)> {
    let mut question = serde_json::to_vec(question)?;
    // A shell's `read` fails on a line without its end.
    question.push(b'\n');
    let mut running = Group::spawn(
        Command::new(&command[0])
            .args(&command[1..])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped()),
    )?;
    let mut input = running.0.stdin.take().expect("piped stdin");
    let output = running.0.stdout.take().expect("piped stdout");
    let (wrote, waiting) = flume::bounded(1);
    std::thread::spawn(move || {
        // A command that doesn't read its question can still answer.
        let _ = input.write_all(&question);
        drop(input);
        let mut text = Vec::new();
        let read = output.take(LONGEST).read_to_end(&mut text);
        let _ = wrote.send(read.ok().map(|_| text));
    });
    Ok((running, waiting))
}

fn read(text: &[u8]) -> Outcome {
    let mut answer: Answer = serde_json::from_slice(text).map_err(|error| {
        eprintln!("Search by topic can't read its command's answer: {error}");
    })?;
    let found = &mut answer.terminals;
    found.sort_by(|a, b| b.score.total_cmp(&a.score));
    // A command that scores each pane can name a terminal twice.
    let mut named = HashSet::new();
    found.retain(|f| named.insert(f.id.clone()));
    Ok(answer)
}

#[cfg(test)]
#[path = "topic_search_tests.rs"]
mod tests;

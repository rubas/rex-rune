//! The open terminal has the phone's size while the phone shows it, so that no line is cut off.
use super::{Entry, frame};
use anyhow::{Context, Result};
use rex_rune::connection::{Command, HostCommand, HostConnection, OwnMode};
use std::time::{Duration, Instant};

type Size = (u16, u16);

/// How long a program may take to draw for the new size before the phone shows it anyway.
const DRAWS: Duration = Duration::from_millis(700);

#[derive(Default)]
pub struct Fit {
    wanted: Option<Size>,
    given: Option<Given>,
    /// While its new size is on the way.
    until: Option<Instant>,
    /// How many claims the server has to answer.
    claims: usize,
}

/// The terminal that has its size from us.
struct Given {
    session: String,
    block: String,
    size: Size,
    before: Size,
}

impl Fit {
    pub fn want(&mut self, size: Option<Size>) {
        self.wanted = size.map(|(cols, rows)| (cols.clamp(20, 500), rows.clamp(5, 300)));
    }

    fn lands(&self) -> bool {
        self.until.is_some_and(|until| Instant::now() < until)
    }

    /// Once for each time that the phone asks. A desktop that takes the terminal back keeps it.
    pub fn apply(&mut self, host: &HostConnection, entry: &Entry, now: Size) -> Result<()> {
        let Some(size) = self.wanted.take() else {
            return Ok(());
        };
        // Any other size is from someone else, so that is the one to give back.
        let lands = self.lands();
        let ours = self.given.take().filter(|g| lands || g.size == now);
        if size == now && ours.as_ref().is_none_or(|g| g.size == size) {
            self.given = ours;
            return Ok(());
        }
        let given = Given {
            session: entry.session.clone(),
            block: entry.id.clone(),
            size,
            before: ours.map_or(now, |g| g.before),
        };
        self.until = Some(Instant::now() + DRAWS);
        self.claim(host, &given, OwnMode::Take)?;
        resize(host, &given, size)?;
        self.given = Some(given);
        Ok(())
    }

    /// How much longer to wait for the first picture in the new size.
    pub fn wait(&mut self, now: Size) -> Option<Duration> {
        let left = self
            .until
            .filter(|_| self.given.as_ref().is_some_and(|g| g.size != now))
            .and_then(|until| until.checked_duration_since(Instant::now()));
        if left.is_none() {
            self.until = None;
        }
        left
    }

    /// Gives the terminal its own size back, unless someone else gave it another one meanwhile.
    /// Then the next client in line has it, such as the desktop.
    pub fn restore(&mut self, host: &HostConnection) -> Result<()> {
        let lands = self.lands();
        self.until = None;
        self.wanted = None;
        let Some(given) = self.given.take() else {
            return Ok(());
        };
        if frame(host, &given.block).is_some_and(|(_, f)| lands || (f.cols, f.rows) == given.size) {
            resize(host, &given, given.before)?;
        }
        self.claim(host, &given, OwnMode::Give)
    }

    /// The same at the end of the connection, which has to stay until the server has done it.
    pub fn leave(mut self, host: &HostConnection) -> Result<()> {
        self.restore(host)?;
        let end = Instant::now() + Duration::from_secs(1);
        let answered = || host.model.lock().expect("host").claim_results.len();
        while answered() < self.claims && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(20));
        }
        Ok(())
    }

    fn claim(&mut self, host: &HostConnection, given: &Given, mode: OwnMode) -> Result<()> {
        self.claims += 1;
        send(
            host,
            HostCommand::Claim {
                session: given.session.clone(),
                blocks: vec![given.block.clone()],
                mode,
            },
        )
    }
}

fn resize(host: &HostConnection, given: &Given, (cols, rows): Size) -> Result<()> {
    send(
        host,
        HostCommand::Terminal {
            session: given.session.clone(),
            block: given.block.clone(),
            // Programs read the size of a cell only to draw images, which the phone doesn't show.
            command: Command::Resize(cols, rows, 8, 16),
        },
    )
}

fn send(host: &HostConnection, command: HostCommand) -> Result<()> {
    host.commands.send(command).ok().context("worker stopped")
}

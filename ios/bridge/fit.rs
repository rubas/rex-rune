//! The open terminal has the phone's size while the phone shows it, so that no line is cut off.
use super::{Entry, frame};
use anyhow::{Context, Result};
use rex_rune::connection::{Command, HostCommand, HostConnection, OwnMode};
use std::time::{Duration, Instant};

type Size = (u16, u16);

/// How long a program may take to draw for the new size before the phone shows it anyway.
const DRAWS: Duration = Duration::from_millis(700);
/// How long its size may take to arrive. Any other size after that is from someone else.
const LANDS: Duration = Duration::from_secs(5);

#[derive(Default)]
pub struct Fit {
    wanted: Option<Size>,
    given: Option<Given>,
    /// How many claims the server has to answer.
    claims: usize,
}

/// The terminal that has its size from us.
struct Given {
    session: String,
    block: String,
    size: Size,
    before: Size,
    since: Instant,
    arrived: bool,
}

impl Given {
    fn is_ours(&self, now: Size) -> bool {
        now == self.size || !self.arrived && self.since.elapsed() < LANDS
    }
}

impl Fit {
    pub fn want(&mut self, size: Option<Size>) {
        self.wanted = size.map(|(cols, rows)| (cols.clamp(20, 500), rows.clamp(5, 300)));
    }

    /// Once for each time that the phone asks. A desktop that takes the terminal back keeps it.
    pub fn apply(&mut self, host: &HostConnection, entry: &Entry, now: Size) -> Result<()> {
        let Some(size) = self.wanted.take() else {
            return Ok(());
        };
        // A size from someone else is the one to give back.
        let ours = self.given.take().filter(|g| g.is_ours(now));
        if size == now && ours.as_ref().is_none_or(|g| g.size == size) {
            self.given = ours;
            return Ok(());
        }
        let given = Given {
            session: entry.session.clone(),
            block: entry.id.clone(),
            size,
            before: ours.map_or(now, |g| g.before),
            since: Instant::now(),
            arrived: false,
        };
        self.claim(host, &given, OwnMode::Take)?;
        resize(host, &given, size)?;
        self.given = Some(given);
        Ok(())
    }

    /// How much longer to wait for the first picture in the new size.
    pub fn wait(&mut self, now: Size) -> Option<Duration> {
        let given = self.given.as_mut()?;
        given.arrived |= given.size == now;
        let left = DRAWS.checked_sub(given.since.elapsed());
        left.filter(|_| !given.arrived)
    }

    /// Gives the terminal its own size back, unless someone else gave it another one meanwhile.
    /// Then the next client in line has it, such as the desktop.
    pub fn restore(&mut self, host: &HostConnection) -> Result<()> {
        self.wanted = None;
        let Some(given) = self.given.take() else {
            return Ok(());
        };
        if frame(host, &given.block).is_some_and(|(_, f)| given.is_ours((f.cols, f.rows))) {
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

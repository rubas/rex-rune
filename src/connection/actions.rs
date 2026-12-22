//! client.action has a server-side 30-second budget, unlike ordinary control requests.
use super::{Client, Shared, projects, relay};
use anyhow::{Result, anyhow};
use rexrs::api::{
    Method,
    client::{Action, ActionResponse, ClientAction},
};
use std::{
    future::Future,
    pin::Pin,
    task::Poll,
    time::{Duration, Instant},
};
use tokio::{
    sync::oneshot,
    time::{Instant as TokioInstant, Sleep},
};

pub const TIMEOUT: Duration = Duration::from_secs(35);
#[derive(Clone)]
pub struct Queued {
    pub generation: u64,
    pub session: Option<String>,
    pub block: Option<String>,
    pub action: ClientAction,
}

/// Project launches share the action queue but carry no session or pane.
/// Catalog reads run separately and never enter this queue.
pub(super) enum Target {
    Commands {
        generation: u64,
        session: Option<String>,
        block: Option<String>,
        tab: Option<TabWatch>,
    },
    Project(Box<projects::Request>),
}

struct Pending {
    target: Target,
    response: oneshot::Receiver<String>,
    timer: Pin<Box<Sleep>>,
    exclusive: bool,
    /// For this computer's action run for a session on another host: its calls there, and
    /// the host's worker that waits for its result (#379).
    relay: Option<relay::Calls>,
}

/// A config action's session and the server's active tab when it was sent.
pub(super) type TabWatch = (String, Option<String>);

impl Pending {
    fn promote(&mut self, deadline: Instant) {
        self.exclusive = false;
        // A prompt can stay open for minutes while other clients switch tabs: a change seen
        // when it finishes is no longer this action's to show.
        if let Target::Commands { tab, .. } = &mut self.target {
            *tab = None;
        }
        let end = TokioInstant::from_std(deadline) + TIMEOUT;
        if end > self.timer.deadline() {
            self.timer.as_mut().reset(end);
        }
        // Rex relaxed its queue for the question, so the host may take typing again.
        if let Some(calls) = &self.relay {
            calls.link().send(relay::ToHost::Promote(deadline));
        }
    }
}

/// Before a prompt, preserve the exclusive action wait. Rex relaxes its ordered queue
/// when the action asks a question; at that point ordinary host work may run again.
/// Outstanding waits belong to this socket only and are never replayed.
#[derive(Default)]
pub(super) struct Waits(Vec<Pending>);

impl Waits {
    pub fn exclusive(&self) -> bool {
        self.0.last().is_some_and(|pending| pending.exclusive)
    }

    pub fn promote(&mut self, deadline: Instant) {
        for pending in &mut self.0 {
            pending.promote(deadline);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn start(
        &mut self,
        control: &mut Client,
        shared: &Shared,
        request: Action,
        target: Target,
        prompt_deadline: Option<Instant>,
        link: Option<relay::Link>,
    ) -> Result<()> {
        let timer = Box::pin(tokio::time::sleep(TIMEOUT));
        match control.transport().detach(Action::NAME, request).await {
            Ok(response) => {
                let mut pending = Pending {
                    target,
                    response,
                    timer,
                    exclusive: true,
                    relay: link.map(relay::Calls::new),
                };
                if let Some(deadline) = prompt_deadline {
                    pending.promote(deadline);
                }
                self.0.push(pending);
                let in_flight = self.0.len();
                shared.update(|m| m.actions_in_flight = in_flight);
                Ok(())
            }
            Err(error) => match link {
                // The host on screen says why; this computer's model is not on screen.
                Some(link) if !is_transport(&error) => {
                    link.send(relay::ToHost::Done(Err(failed(&error))));
                    Ok(())
                }
                _ => action_error(shared, target, error),
            },
        }
    }

    /// Hand a `client_call_requested` call to the host its action runs for, or say at once
    /// why not: the answer to send now, if any.
    pub fn call(&mut self, call: relay::Requested) -> Option<rexrs::api::client::Reply> {
        let relay::Requested {
            call_id,
            server,
            method,
            args,
        } = call;
        let calls = self
            .0
            .iter_mut()
            .filter_map(|pending| pending.relay.as_mut())
            .find(|calls| !server.is_empty() && calls.token() == server);
        let Some(calls) = calls else {
            log::warn!("relay: refused a call no running action asked for ({method})");
            return Some(relay::reply(call_id, Err(relay::stray())));
        };
        match calls.call(call_id.clone(), method, args) {
            Ok(()) => None,
            Err(error) => Some(relay::reply(call_id, Err(error))),
        }
    }

    /// The next thing an action needs: an answer to pass on for one of its relayed calls,
    /// or its own end. Cancel-safe until one is ready. This arm also runs in the exclusive
    /// wait, so an earlier promoted action can still finish there.
    pub async fn ready(&mut self, shared: &Shared) -> Ready {
        enum Got {
            Answer(String, relay::Answer),
            Done(
                Box<Pending>,
                Option<Result<String, oneshot::error::RecvError>>,
            ),
        }
        let got = std::future::poll_fn(|cx| {
            for pending in self.0.iter_mut() {
                if let Some(calls) = pending.relay.as_mut()
                    && let Poll::Ready((call_id, answer)) = calls.poll_answer(cx)
                {
                    return Poll::Ready(Got::Answer(call_id, answer));
                }
            }
            for (index, pending) in self.0.iter_mut().enumerate() {
                if let Poll::Ready(response) = Pin::new(&mut pending.response).poll(cx) {
                    return Poll::Ready(Got::Done(Box::new(self.0.remove(index)), Some(response)));
                }
                if pending.timer.as_mut().poll(cx).is_ready() {
                    return Poll::Ready(Got::Done(Box::new(self.0.remove(index)), None));
                }
            }
            Poll::Pending
        })
        .await;
        match got {
            Got::Answer(call_id, answer) => Ready::Reply(relay::reply(call_id, answer)),
            Got::Done(pending, reply) => Ready::Finished(self.settle(shared, *pending, reply)),
        }
    }

    /// Gives back a config action's [`TabWatch`] when it finished without asking the client
    /// to act and no other action is out, so the caller can read whether it switched the
    /// tab.
    fn settle(
        &mut self,
        shared: &Shared,
        pending: Pending,
        reply: Option<Result<String, oneshot::error::RecvError>>,
    ) -> Result<Option<TabWatch>> {
        let in_flight = self.0.len();
        shared.update(|m| m.actions_in_flight = in_flight);
        let text =
            reply.ok_or_else(|| anyhow!("Rex client.action timed out; action was not retried"));
        if let Some(calls) = pending.relay {
            // The host's worker shows the outcome and runs what came back against its own
            // session; nothing of it belongs to this computer's sessions.
            let outcome = match text {
                Err(error) => Err(format!("This computer's action failed: {error}")),
                Ok(Err(error)) => return Err(rexrs::Error::transport(error).into()),
                Ok(Ok(text)) => crate::transport::detached_result::<ActionResponse>(&text)
                    .map(|reply| reply.client_actions)
                    .map_err(|error| failed(&error)),
            };
            calls.link().send(relay::ToHost::Done(outcome));
            return Ok(None);
        }
        let text = text?.map_err(rexrs::Error::transport)?;
        let reply: ActionResponse = match crate::transport::detached_result(&text) {
            Ok(reply) => reply,
            Err(error) => return action_error(shared, pending.target, error).map(|()| None),
        };
        let (generation, session, block, tab) = match pending.target {
            Target::Project(request) => {
                request.finish(shared, Ok(reply.result.unwrap_or_default()));
                return Ok(None);
            }
            Target::Commands {
                generation,
                session,
                block,
                tab,
            } => (generation, session, block, tab),
        };
        if reply.client_actions.is_empty() {
            return Ok(tab.filter(|_| self.0.is_empty()));
        }
        shared.update(|m| {
            m.client_actions
                .extend(reply.client_actions.into_iter().map(|action| Queued {
                    generation,
                    session: session.clone(),
                    block: block.clone(),
                    action,
                }));
        });
        Ok(None)
    }
}

/// What [`Waits::ready`] found.
pub(super) enum Ready {
    /// Send this `client.reply` for a relayed call.
    Reply(rexrs::api::client::Reply),
    Finished(Result<Option<TabWatch>>),
}

fn is_transport(error: &rexrs::Error) -> bool {
    !matches!(
        error,
        rexrs::Error::Json(_) | rexrs::Error::RequestTooLarge { .. } | rexrs::Error::Api(_)
    )
}

fn failed(error: &rexrs::Error) -> String {
    format!("This computer's action failed: {error}")
}

fn action_error(shared: &Shared, target: Target, error: rexrs::Error) -> Result<()> {
    // Request sizing, typed reply decoding and server refusals all leave the
    // connection usable. Show the failure where the request originated.
    if is_transport(&error) {
        return Err(error.into());
    }
    match target {
        Target::Project(request) => request.failed(shared, error),
        Target::Commands { .. } if error.api().is_some() => return Err(error.into()),
        Target::Commands { .. } => {
            shared.update(|m| m.notice = Some(format!("Rex client.action failed: {error}")))
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn action_promotion_extends_the_wait_and_does_not_shorten_it() {
        let now = TokioInstant::now();
        let (_send, response) = oneshot::channel();
        let mut waits = Waits(vec![Pending {
            target: Target::Commands {
                generation: 0,
                session: None,
                block: None,
                tab: Some(("session".into(), Some("tab".into()))),
            },
            response,
            timer: Box::pin(tokio::time::sleep_until(now + TIMEOUT)),
            exclusive: true,
            relay: None,
        }]);
        assert!(waits.exclusive());
        let expected = now + Duration::from_secs(300) + TIMEOUT;
        waits.promote((now + Duration::from_secs(300)).into_std());
        assert!(!waits.exclusive());
        assert!(
            matches!(waits.0[0].target, Target::Commands { tab: None, .. }),
            "a prompted action's tab change is not followed"
        );
        assert_eq!(waits.0[0].timer.deadline(), expected);
        waits.promote(now.into_std());
        assert_eq!(waits.0[0].timer.deadline(), expected);
    }
}

//! Project launches share the action queue but carry no session or pane. Catalog reads run
//! separately and never enter it.
use super::*;

impl Waits {
    pub async fn start_project(
        &mut self,
        control: &mut Client,
        shared: &Shared,
        request: Box<projects::Request>,
        prompt_deadline: Option<Instant>,
    ) -> Result<()> {
        let timer = Box::pin(tokio::time::sleep(TIMEOUT));
        let sent = control.transport().detach(Action::NAME, request.action());
        let response = match sent.await {
            Ok(response) => response,
            Err(error) => return failed(shared, *request, error),
        };
        let mut pending = Pending {
            generation: 0,
            session: None,
            block: None,
            response,
            timer,
            exclusive: true,
            tab: None,
            relay: None,
            project: Some(request),
        };
        if let Some(deadline) = prompt_deadline {
            pending.promote(deadline);
        }
        self.0.push(pending);
        let in_flight = self.0.len();
        shared.update(|m| m.actions_in_flight = in_flight);
        Ok(())
    }
}

pub(super) fn settle(shared: &Shared, request: projects::Request, text: &str) -> Result<()> {
    match crate::transport::detached_result::<ActionResponse>(text) {
        Ok(reply) => {
            request.finish(shared, Ok(reply.result.unwrap_or_default()));
            Ok(())
        }
        Err(error) => failed(shared, request, error),
    }
}

/// Request sizing, typed reply decoding and server refusals all leave the connection usable.
/// The project page that asked shows them.
fn failed(shared: &Shared, request: projects::Request, error: rexrs::Error) -> Result<()> {
    if is_transport(&error) {
        return Err(error.into());
    }
    request.failed(shared, error);
    Ok(())
}

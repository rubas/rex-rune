//! Sockets for reads that must not hold up a host's control connection.
use super::*;

/// The endpoint is the one already resolved by this worker, including any
/// SSH tunnel. A server action on the main control socket would stall input.
pub(super) async fn discovery(shared: &Shared, endpoint: &str, name: &str) -> Result<Client> {
    let socket =
        transport::socket_via(&shared.dial, endpoint, "/api/control", "rex.control.v1").await?;
    transport::discovery_from_socket(socket, name).await
}

impl HostModel {
    /// Whether the host's Rex config has a Lua action `name`, which such a socket can run.
    pub fn offers_lua_action(&self, name: &str) -> bool {
        self.connected
            && self.keymap.as_ref().is_some_and(|k| {
                k.reply
                    .actions
                    .iter()
                    .any(|a| a.name == name && a.kind.as_deref() == Some("lua"))
            })
    }
}

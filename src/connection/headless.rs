//! A connection without a window.
use super::*;

impl HostConnection {
    /// Headless clients can't answer remote UI requests. Never offer them as prompt targets.
    pub fn spawn_headless(endpoint: String, label: String) -> Self {
        Self::spawn_internal(
            endpoint,
            Startup {
                kind: rexrs::ClientKind::Other,
                label,
                preferred: None,
                create: None,
                block: None,
                theme: None,
                ssh_auth_sock: None,
                auto_retry: AutoRetry::On,
                prompts_enabled: false,
                max_api_revision: transport::API_REVISION,
                dial: transport::DialContext::direct(),
                #[cfg(test)]
                ssh_program: None,
                #[cfg(test)]
                tunnel_dir: None,
            },
            false,
        )
    }
}

//! Shared blocking HTTP client

use std::{sync::OnceLock, time::Duration};

use reqwest::blocking::Client;

static CLIENT: OnceLock<Client> = OnceLock::new();

/// Returns the process-wide HTTP client for GitHub and LLM requests
///
/// Built once with the `slopctl` user agent, a 30 s connect timeout, and a 300 s request timeout.
///
/// # Panics
///
/// Panics if the TLS backend cannot be initialized, which leaves no way to make any request.
pub(crate) fn client() -> &'static Client
{
    CLIENT.get_or_init(|| {
        Client::builder()
            .user_agent("slopctl")
            .connect_timeout(Duration::from_secs(30))
            .timeout(Duration::from_secs(300))
            .build()
            .expect("failed to build HTTP client")
    })
}

//! The HTTP client of the channel pages, the avatars and the thumbnails.

use std::time::Duration;

use anyhow::Context;

#[cfg(test)]
pub(crate) mod server;

/// A clone shares the connections of the client.
pub(crate) fn http_client(timeout: Duration) -> anyhow::Result<reqwest::Client> {
    reqwest::Client::builder()
        .user_agent(concat!("youtr/", env!("CARGO_PKG_VERSION")))
        .timeout(timeout)
        .build()
        .context("build the HTTP client")
}

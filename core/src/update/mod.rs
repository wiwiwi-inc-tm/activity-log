//! Where the desktop's releases live, shared by the desktop and the release checker.

use std::fmt;

use reqwest::Url;

#[cfg(test)]
mod tests;

pub const REPOSITORY: &str = "wiwiwi-inc-tm/activity-log";

pub fn manifest_url() -> Url {
    Url::parse(&format!(
        "https://github.com/{REPOSITORY}/releases/latest/download/latest.json"
    ))
    .expect("the release manifest URL is fixed")
}

pub fn release_page(version: &str) -> String {
    format!("https://github.com/{REPOSITORY}/releases/tag/v{version}")
}

pub fn asset_prefix(version: &str) -> String {
    format!("https://github.com/{REPOSITORY}/releases/download/v{version}/")
}

/// A refused update command. Network and install failures are shown in the update state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateCommandError {
    /// Updates are off here (the dev profile, or not an installed bundle).
    Off,
    /// A check, a download or an install is already running.
    Busy,
    /// The state or the version does not allow it (anymore).
    Stale,
}

impl fmt::Display for UpdateCommandError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Off => "Activity Log cannot update itself here",
            Self::Busy => "An update operation is already in progress",
            Self::Stale => "This update is no longer offered or not ready",
        })
    }
}

impl std::error::Error for UpdateCommandError {}

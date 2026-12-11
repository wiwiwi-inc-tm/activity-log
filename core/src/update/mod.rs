//! The desktop's release source, install location gate, and offer rule.

use std::{
    ffi::OsStr,
    fmt,
    path::{Component, Path},
};

use reqwest::Url;
use semver::Version;

use crate::{
    model::{UpdateDelivery, UpdatesOff},
    profile::Profile,
};

mod fetch;
pub mod signature;

pub use fetch::{Manifest, download, fetch_manifest};
pub use signature::key_id;

#[cfg(test)]
mod tests;

pub const REPOSITORY: &str = "wiwiwi-inc-tm/activity-log";

pub fn manifest_url() -> Url {
    Url::parse(&format!(
        "https://github.com/{REPOSITORY}/releases/latest/download/latest.json"
    ))
    .expect("the release manifest URL is fixed")
}

pub fn release_page(version: &Version) -> String {
    format!("https://github.com/{REPOSITORY}/releases/tag/v{version}")
}

pub fn asset_prefix(version: &Version) -> String {
    format!("https://github.com/{REPOSITORY}/releases/download/v{version}/")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bundle {
    Nsis,
    AppImage,
    Deb,
    Rpm,
    App,
}

impl Bundle {
    fn name(self) -> &'static str {
        match self {
            Self::Nsis => "nsis",
            Self::AppImage => "appimage",
            Self::Deb => "deb",
            Self::Rpm => "rpm",
            Self::App => "app",
        }
    }
}

/// `path` is the AppImage itself for an AppImage and the executable for other bundles.
pub fn install_location(
    path: Option<&Path>,
    bundle: Option<Bundle>,
    profile: Profile,
) -> Result<UpdateDelivery, UpdatesOff> {
    if profile == Profile::Dev {
        return Err(UpdatesOff::DevProfile);
    }
    match bundle {
        Some(Bundle::Nsis) => Ok(UpdateDelivery::InPlace),
        Some(Bundle::AppImage) if path.is_some_and(|path| !path.as_os_str().is_empty()) => {
            Ok(UpdateDelivery::InPlace)
        }
        Some(Bundle::Deb | Bundle::Rpm) => Ok(UpdateDelivery::SystemPackage),
        Some(Bundle::App) if path.is_some_and(is_app_executable) => Ok(UpdateDelivery::InPlace),
        _ => Err(UpdatesOff::NotBundled),
    }
}

fn is_app_executable(path: &Path) -> bool {
    let mut tail = path.components().rev();
    matches!(tail.next(), Some(Component::Normal(_)))
        && tail.next() == Some(Component::Normal(OsStr::new("MacOS")))
        && tail.next() == Some(Component::Normal(OsStr::new("Contents")))
        && matches!(tail.next(), Some(Component::Normal(app)) if Path::new(app).extension() == Some(OsStr::new("app")))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyId(u64);

impl fmt::Display for KeyId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:016X}", self.0)
    }
}

pub fn target(os: &str, arch: &str, bundle: Bundle, key: KeyId) -> String {
    format!("{os}-{arch}-{}-{key}", bundle.name())
}

pub fn offer_for(installed: &Version, manifest: &Manifest) -> Option<Version> {
    let offered = &manifest.version;
    (offered.pre.is_empty() && offered.cmp_precedence(installed).is_gt()).then(|| offered.clone())
}

/// A refused install command. Network and install failures are shown in the update state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateCommandError {
    NotOffered,
    Busy,
    NotInstallable,
}

impl fmt::Display for UpdateCommandError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NotOffered => "This version is no longer offered",
            Self::Busy => "An update operation is already in progress",
            Self::NotInstallable => "Activity Log cannot install an update here",
        })
    }
}

impl std::error::Error for UpdateCommandError {}

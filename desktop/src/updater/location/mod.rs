//! Whether this copy of the app can update itself, and how.

use std::{
    ffi::OsStr,
    path::{Component, Path, PathBuf},
};

use activity_log_core::{
    model::{UpdateDelivery, UpdatesOff},
    profile::Profile,
};
use tauri::utils::config::BundleType;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
use self::linux as imp;
#[cfg(not(target_os = "linux"))]
mod fallback;
#[cfg(not(target_os = "linux"))]
use self::fallback as imp;

#[cfg(test)]
mod tests;

/// `path` is the one the plugin installs to: the AppImage itself for an AppImage, the
/// executable for the other bundles.
pub(crate) fn delivery(
    path: Option<&Path>,
    bundle: Option<&BundleType>,
    profile: Profile,
) -> Result<UpdateDelivery, UpdatesOff> {
    if profile == Profile::Dev {
        return Err(UpdatesOff::DevProfile);
    }
    match bundle {
        Some(BundleType::Nsis) => Ok(UpdateDelivery::InPlace),
        Some(BundleType::AppImage) if path.is_some_and(|path| !path.as_os_str().is_empty()) => {
            Ok(UpdateDelivery::InPlace)
        }
        Some(BundleType::Deb | BundleType::Rpm) => Ok(UpdateDelivery::SystemPackage),
        Some(BundleType::App) if path.is_some_and(is_app_executable) => Ok(UpdateDelivery::InPlace),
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

/// The path the plugin installs to: Tauri's outer path for an AppImage, which the plugin takes
/// from the same `Env`, and the executable for the other bundles.
pub(crate) fn plugin_path(env: &tauri::Env, bundle: Option<&BundleType>) -> Option<PathBuf> {
    if bundle == Some(&BundleType::AppImage) {
        return imp::appimage(env);
    }
    tauri::utils::platform::current_exe().ok()
}

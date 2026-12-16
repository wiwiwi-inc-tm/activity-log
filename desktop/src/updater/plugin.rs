//! The updater plugin as the app uses it: its builder, the release rule, and what its errors
//! mean on the wire and in Logs. Included by `tests/windows_update_refusal.rs`.

use std::{io::ErrorKind, time::Duration};

use activity_log_core::{
    diagnostics,
    model::{UpdateDelivery, UpdateFailure},
};
use semver::Version;
use tauri::{AppHandle, Runtime, Url};
use tauri_plugin_updater::{Error, Updater, UpdaterExt};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);
/// Between two reads, for the manifest and the installer alike; a whole-request timeout would
/// cut off a slow but steady download.
const READ_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Transport {
    /// Every request and redirect is `https`, the download URL from the unsigned manifest too.
    HttpsOnly,
    /// The tests' loopback server.
    #[cfg(test)]
    LoopbackHttp,
}

pub(crate) fn updater<R: Runtime>(
    app: &AppHandle<R>,
    endpoint: Url,
    transport: Transport,
) -> tauri_plugin_updater::Result<Updater> {
    let https_only = match transport {
        Transport::HttpsOnly => true,
        #[cfg(test)]
        Transport::LoopbackHttp => false,
    };
    app.updater_builder()
        .endpoints(vec![endpoint])?
        .version_comparator(|installed, release| stable_newer(&installed, &release.version))
        .configure_client(move |client| {
            client
                .connect_timeout(CONNECT_TIMEOUT)
                .read_timeout(READ_TIMEOUT)
                .https_only(https_only)
        })
        // The default hook hides every Windows window and frees resources before
        // `ShellExecuteW`, which may still refuse the installer.
        .on_before_exit(|| {})
        .build()
}

/// Only a stable release newer than the installed one is offered; build metadata does not make
/// a version newer.
pub(crate) fn stable_newer(installed: &Version, offered: &Version) -> bool {
    offered.pre.is_empty() && offered.cmp_precedence(installed).is_gt()
}

pub(crate) fn failure_of(error: &Error) -> UpdateFailure {
    match error {
        Error::Reqwest(error) if error.is_timeout() || error.is_connect() => UpdateFailure::Offline,
        Error::Reqwest(_)
        | Error::ReleaseNotFound
        | Error::Network(_)
        | Error::TargetNotFound(_)
        | Error::TargetsNotFound(_)
        | Error::Serialization(_) => UpdateFailure::Unavailable,
        Error::Minisign(_)
        | Error::Base64(_)
        | Error::SignatureUtf8(_)
        | Error::SignedVersionMismatch { .. }
        | Error::MissingSignedVersion => UpdateFailure::BadSignature,
        Error::TempDirNotOnSameMountPoint => UpdateFailure::NotWritable,
        Error::Io(error) if error.kind() == ErrorKind::ReadOnlyFilesystem => {
            UpdateFailure::NotWritable
        }
        Error::PackageInstallFailed | Error::DebInstallFailed | Error::AuthenticationFailed => {
            UpdateFailure::PackageManagerRefused
        }
        _ => UpdateFailure::Failed,
    }
}

/// Only a failure known to precede launch or follow completion permits another install.
/// For deb/rpm the plugin can return Io from spawn, writing sudo's stdin *or* wait.
pub(crate) fn install_failure(delivery: UpdateDelivery, error: &Error) -> UpdateFailure {
    match error {
        Error::Io(_) if delivery == UpdateDelivery::InPlace => failure_of(error),
        #[cfg(windows)]
        Error::Extract(_) => failure_of(error),
        Error::Minisign(_)
        | Error::Base64(_)
        | Error::SignatureUtf8(_)
        | Error::SignedVersionMismatch { .. }
        | Error::MissingSignedVersion
        | Error::TempDirNotOnSameMountPoint
        | Error::TempDirNotFound
        | Error::BinaryNotFoundInArchive
        | Error::InvalidUpdaterFormat
        | Error::PreviousAppNotRestored(_)
        | Error::PackageInstallFailed
        | Error::DebInstallFailed
        | Error::AuthenticationFailed => failure_of(error),
        _ => UpdateFailure::InstallUncertain,
    }
}

/// One Logs entry for `error`, without the addresses (a redirect's carries a signed query) or
/// the signature some variants hold.
pub(crate) fn log(action: &str, error: Error) {
    let detail = match error {
        Error::Reqwest(error) => describe(&error.without_url()),
        // Its message quotes the field that did not parse, such as an address.
        Error::Serialization(_) => "The update manifest is not valid".into(),
        // It holds the whole signature.
        Error::SignatureUtf8(_) => "The update signature is not valid UTF-8".into(),
        Error::PreviousAppNotRestored(_) => {
            diagnostics::error("updater", format!("{action} failed: {error}"));
            return;
        }
        error => error.to_string(),
    };
    diagnostics::warn("updater", format!("{action} failed: {detail}"));
}

/// `error` and its causes, leaving out each nested reqwest error, whose text ends in its
/// address: under `https_only` a refused redirect nests the refusal of the address it names.
pub(crate) fn describe(error: &(dyn std::error::Error + 'static)) -> String {
    let mut detail = error.to_string();
    let mut source = error.source();
    while let Some(cause) = source {
        if !cause.is::<reqwest::Error>() {
            detail = format!("{detail}: {cause}");
        }
        source = cause.source();
    }
    detail
}

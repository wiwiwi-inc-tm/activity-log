use std::io::ErrorKind;

use activity_log_core::{diagnostics, model::UpdateFailure, update};
use tauri::{AppHandle, Runtime};
use tauri_plugin_updater::{Error, Update, Updater, UpdaterExt};

pub(super) fn builder<R: Runtime>(
    app: &AppHandle<R>,
    target: String,
) -> tauri_plugin_updater::Result<Updater> {
    app.updater_builder()
        .endpoints(vec![update::manifest_url()])?
        .target(target)
        // The default hook hides Windows windows and clears resources before ShellExecuteW.
        .on_before_exit(|| {})
        .build()
}

pub(super) trait Install: Send + Sync {
    fn install(&self, update: &Update, bytes: &[u8]) -> Result<(), InstallError>;
}

pub(super) struct NativeInstall;

impl Install for NativeInstall {
    fn install(&self, update: &Update, bytes: &[u8]) -> Result<(), InstallError> {
        update.install(bytes).map_err(InstallError::from)
    }
}

#[derive(Debug)]
pub(super) struct InstallError {
    failure: UpdateFailure,
    pub(super) cause: Error,
}

impl From<Error> for InstallError {
    fn from(cause: Error) -> Self {
        let failure = match &cause {
            Error::Minisign(_)
            | Error::SignedVersionMismatch { .. }
            | Error::MissingSignedVersion
            | Error::Base64(_)
            | Error::SignatureUtf8(_) => UpdateFailure::BadSignature,
            Error::TempDirNotOnSameMountPoint => UpdateFailure::NotWritable,
            Error::Io(error) if error.kind() == ErrorKind::ReadOnlyFilesystem => {
                UpdateFailure::NotWritable
            }
            Error::PackageInstallFailed | Error::DebInstallFailed | Error::AuthenticationFailed => {
                UpdateFailure::PackageManagerRefused
            }
            _ => UpdateFailure::InstallFailed,
        };
        Self { failure, cause }
    }
}

impl InstallError {
    pub(super) fn log(self) -> UpdateFailure {
        match self.cause {
            Error::PreviousAppNotRestored(_) => {
                diagnostics::error("updater", self.cause.to_string())
            }
            Error::SignatureUtf8(_) => {
                diagnostics::warn("updater", "The update signature is not valid UTF-8")
            }
            cause => diagnostics::warn("updater", format!("Update install failed: {cause}")),
        }
        self.failure
    }
}

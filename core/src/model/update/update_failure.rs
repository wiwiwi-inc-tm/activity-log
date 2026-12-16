use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Why a check, a download or an install failed, as the dashboard tells it apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub enum UpdateFailure {
    /// No connection, or no answer in time.
    Offline,
    /// The release or its installer could not be read.
    Unavailable,
    BadSignature,
    NotWritable,
    PackageManagerRefused,
    /// The installer may still be running. This process cannot start another update.
    InstallUncertain,
    Failed,
}

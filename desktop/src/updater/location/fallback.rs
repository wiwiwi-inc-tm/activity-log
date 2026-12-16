use std::path::PathBuf;

/// AppImages exist on Linux only.
pub(super) fn appimage(_env: &tauri::Env) -> Option<PathBuf> {
    None
}

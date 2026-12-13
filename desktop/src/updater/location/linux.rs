use std::path::PathBuf;

/// Tauri's outer AppImage path, the one the plugin installs to.
pub(super) fn appimage(env: &tauri::Env) -> Option<PathBuf> {
    env.appimage.as_ref().map(PathBuf::from)
}

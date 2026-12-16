//! Writing `config.toml`. Every writer (the CLI, the desktop settings) goes through
//! [`edit_config`]: under an interprocess lock it reads the file again, checks the writer's
//! precondition, applies the change, checks the result can be read, and publishes it as a new
//! owner-only file that replaces the old one atomically. A file that would not change is never
//! written.

use std::{
    fs::{self, File},
    io,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use anyhow::anyhow;

use super::{
    CONFIG_LIMIT, ConfigEditError, ConfigError, ConfigFile, ContentId, LoadError, NO_LOCATION,
    precondition, read_config_file,
};
use crate::{
    platform::private_file::{
        Folder, PrivateFileError, ReplaceError, create_private_folder, open_folder,
    },
    settings::{Conflict, Precondition},
    vault::Sealer,
};

#[cfg(test)]
mod tests;

/// How long a writer waits for another one before giving up.
const LOCK_WAIT: Duration = Duration::from_secs(5);
const LOCK_RETRY: Duration = Duration::from_millis(50);
/// Shortens the wait, for tests that run the CLI against a held lock.
const LOCK_WAIT_VARIABLE: &str = "ACTIVITY_LOG_LOCK_WAIT_MS";

pub struct Edited<T> {
    pub value: T,
    /// The file as written (or as found, when nothing had to be written).
    pub file: ConfigFile,
    pub content: ContentId,
    /// Problems in single connections of the result, for the caller to log after the write.
    pub warnings: Vec<String>,
}

#[derive(Debug)]
pub enum EditError {
    /// No settings location: nothing was read or written.
    NoLocation,
    /// Another process held the lock for the whole wait.
    Busy,
    /// The precondition failed: the connection was changed, replaced or removed by another
    /// writer. Nothing was written.
    Conflict(Conflict),
    /// The file changed while a copy of it was edited (`config edit`); nothing was written.
    FileChanged { name: String },
    /// The writer creates the file (`Precondition::FileAbsent`) and another writer wrote it
    /// first; nothing was written.
    FileExists,
    /// The change was refused; nothing was written.
    Rejected(ConfigEditError),
    /// The file as found, or the text the user edited, is not a valid configuration; nothing
    /// was written.
    Invalid(ConfigError),
    /// Reading the existing settings failed before applying the edit.
    Read(LoadError),
    /// The proposed settings would exceed the reader's limit.
    TooLarge,
    /// The location cannot hold private files; nothing was written.
    Unprotectable { location: PathBuf },
    /// The store this program seals new secrets with gave no key (missing, refusing or
    /// failing); nothing was read under the lock or written.
    SecretStore(crate::vault::StoreError),
    /// Reading, locking or writing failed, or the edit stopped; the file is as it was.
    Internal(anyhow::Error),
}

impl EditError {
    /// The message for the user, naming a conflicting connection by `label` when given.
    pub fn message(&self, label: Option<&str>) -> String {
        match self {
            Self::Conflict(conflict) => conflict.message(
                label
                    .or(conflict.label.as_deref())
                    .unwrap_or(&conflict.connection.to_string()),
            ),
            other => other.to_string(),
        }
    }
}

impl std::fmt::Display for EditError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoLocation => write!(f, "{NO_LOCATION}"),
            Self::Busy => write!(f, "The settings file is busy; try again."),
            Self::Conflict(_) => write!(f, "{}", self.message(None)),
            Self::FileChanged { name } => write!(f, "{name} changed while you were editing"),
            Self::FileExists => write!(
                f,
                "Another program wrote the settings first; nothing was written."
            ),
            Self::Rejected(err) => write!(f, "{err}"),
            Self::Invalid(err) => write!(f, "{err}"),
            Self::Read(err) => write!(f, "{err}"),
            Self::TooLarge => write!(
                f,
                "The edited settings exceed {CONFIG_LIMIT} bytes. Reduce their size and try again."
            ),
            Self::Internal(err) => write!(f, "{err:#}"),
            Self::SecretStore(err) => write!(f, "The secret was not saved: {err}"),
            Self::Unprotectable { location } => write!(
                f,
                "{} cannot keep the settings private; choose another location with \
                 ACTIVITY_LOG_CONFIG or --config",
                location.display()
            ),
        }
    }
}

impl std::error::Error for EditError {}

/// Edits the config file at `path` under the config lock. Callers without a location report
/// [`EditError::NoLocation`] before this is reached.
///
/// `sealing` is the key a writer that brings a new secret read before the lock: then every
/// secret the file holds as plain text is sealed with it, and before anything is published
/// each value it sealed is opened from the bytes about to be written, for the binding they
/// name. A change of what a sealed secret is bound to, without the secret, is refused.
pub fn edit_config<T>(
    path: &Path,
    precondition: Precondition,
    sealing: Option<&Sealer>,
    change: impl FnOnce(&mut ConfigFile) -> Result<T, ConfigEditError>,
) -> Result<Edited<T>, EditError> {
    edit_config_with(lock(path)?, precondition, sealing, change)
}

/// `bytes` written owner-only beside the config file under `name`, under its lock, the file
/// itself left as it is.
pub(in crate::settings) fn record_beside(
    path: &Path,
    name: &str,
    limit: u32,
    bytes: &[u8],
) -> Result<(), EditError> {
    lock(path)?.record(name, limit, bytes)
}

/// [`edit_config`], then, once the file is published and with the lock still held, `record`'s
/// bytes written owner-only beside it under `name`: a record no other writer may see without
/// the file. The edit stands whatever the record's write gives, which is returned beside it.
pub(in crate::settings) fn edit_config_recorded<T>(
    path: &Path,
    precondition: Precondition,
    sealing: Option<&Sealer>,
    change: impl FnOnce(&mut ConfigFile) -> Result<T, ConfigEditError>,
    name: &str,
    limit: u32,
    record: impl FnOnce(&T) -> Vec<u8>,
) -> Result<(Edited<T>, Result<(), EditError>), EditError> {
    let locked = lock(path)?;
    let edited = edit_locked(&locked, precondition, sealing, change)?;
    let recorded = locked.record(name, limit, &record(&edited.value));
    Ok((edited, recorded))
}

type TryLock<'a> = &'a dyn Fn(&File) -> Result<(), fs::TryLockError>;

fn edit_config_with<T>(
    locked: Locked,
    precondition: Precondition,
    sealing: Option<&Sealer>,
    change: impl FnOnce(&mut ConfigFile) -> Result<T, ConfigEditError>,
) -> Result<Edited<T>, EditError> {
    edit_locked(&locked, precondition, sealing, change)
}

fn edit_locked<T>(
    locked: &Locked,
    precondition: Precondition,
    sealing: Option<&Sealer>,
    change: impl FnOnce(&mut ConfigFile) -> Result<T, ConfigEditError>,
) -> Result<Edited<T>, EditError> {
    let found = locked.read()?;
    if matches!(precondition, Precondition::FileAbsent) && found.is_some() {
        return Err(EditError::FileExists);
    }
    let mut file = ConfigFile::parse(&locked.path, found.as_deref().unwrap_or_default())
        .map_err(EditError::Invalid)?;
    let as_read = file.to_string();
    let before = file.clone();
    precondition::check(&file, &precondition).map_err(EditError::Conflict)?;
    let value = change(&mut file).map_err(EditError::Rejected)?;
    if let Some((connection, secret)) = file.rebound(&before).into_iter().next() {
        return Err(EditError::Rejected(ConfigEditError::BindingChanged {
            connection,
            secret: secret.name,
        }));
    }
    if let Some((connection, secret, why)) = file.unbindable(&before) {
        return Err(EditError::Rejected(ConfigEditError::SecretUnbound {
            connection,
            secret: secret.name,
            why,
        }));
    }
    // The change was accepted: a failure here is the writer's own.
    file.assign_instances()
        .map_err(|err| EditError::Internal(anyhow!(err).context("Giving connections instances")))?;
    let defaults = match sealing {
        Some(sealer) => {
            let new = file.new_plain_secrets(Some(&before));
            Some(file.seal_plain(sealer).report(&new)?)
        }
        None => None,
    };
    let serialized = file.to_string();
    // An edit that changed nothing keeps the file's own bytes: its spelling, comments and line
    // endings.
    let content = match &found {
        Some(found) if serialized == as_read => found.clone(),
        found => with_line_endings_of(serialized, found.as_deref()),
    };
    if let Some(sealer) = sealing {
        check_sealed(&locked.path, &content, sealer, Some(&before))?;
    }
    let written = locked.write_checked(found.as_deref(), content)?;
    if let Some(defaults) = defaults {
        defaults.log();
    }
    Ok(Edited {
        value,
        file: written.file,
        content: written.content,
        warnings: written.warnings,
    })
}

/// A writer's output must fit before we parse it, including when checking sealed values.
fn parse_written(path: &Path, content: &[u8]) -> Result<ConfigFile, EditError> {
    if content.len() > CONFIG_LIMIT as usize {
        return Err(EditError::TooLarge);
    }
    ConfigFile::parse(path, content).map_err(|err| {
        EditError::Internal(anyhow!(err).context("The written settings do not read back"))
    })
}

/// Opens each value `sealer`'s key sealed in `content`, the bytes about to be published, for
/// the binding that file names: one that does not open fails the edit, and nothing is written.
/// Only values stored otherwise than in `before`, the file as read under the lock, are opened.
pub(super) fn check_sealed(
    path: &Path,
    content: &[u8],
    sealer: &Sealer,
    before: Option<&ConfigFile>,
) -> Result<(), EditError> {
    parse_written(path, content)?
        .check_opens(sealer, before)
        .map_err(|(connection, secret, why)| {
            EditError::Internal(anyhow!(
                "{connection}: the sealed {} does not open before it is written ({why:?})",
                secret.name
            ))
        })
}

/// `text` with CRLF line endings when `found` uses them throughout.
pub(super) fn with_line_endings_of(text: String, found: Option<&[u8]>) -> Vec<u8> {
    let crlf = found.is_some_and(|found| {
        let lines = found.iter().filter(|byte| **byte == b'\n').count();
        lines > 0 && found.windows(2).filter(|pair| pair == b"\r\n").count() == lines
    });
    if crlf {
        text.replace("\r\n", "\n")
            .replace('\n', "\r\n")
            .into_bytes()
    } else {
        text.into_bytes()
    }
}

/// A file the app wrote (or found as it would have written it).
pub(super) struct Written {
    pub file: ConfigFile,
    pub content: ContentId,
    pub warnings: Vec<String>,
}

/// The config lock, held until dropped, and the file it guards. The lock file, the reads and
/// the publication all go through the one folder handle taken here.
pub(super) struct Locked {
    folder: Folder,
    name: String,
    /// The config file, with a link resolved to its target, for messages.
    pub path: PathBuf,
    _lock: File,
}

pub(super) fn read_for_edit(
    folder: &Folder,
    name: &str,
    path: &Path,
) -> Result<Option<Vec<u8>>, EditError> {
    let failed = |source| {
        EditError::Read(LoadError::Read {
            path: path.to_owned(),
            source,
        })
    };
    let Some(file) = folder.open_read(name).map_err(failed)? else {
        return Ok(None);
    };
    read_config_file(path, file).map(Some).map_err(failed)
}

impl Locked {
    fn record(&self, name: &str, limit: u32, bytes: &[u8]) -> Result<(), EditError> {
        if bytes.len() > limit as usize {
            return Err(EditError::Internal(anyhow!(io::Error::new(
                io::ErrorKind::FileTooLarge,
                format!("{name} exceeds {limit} bytes")
            ))));
        }
        self.folder.replace(name, bytes).map_err(|err| match err {
            ReplaceError::Unprotectable { location } => EditError::Unprotectable { location },
            err @ ReplaceError::Failed { .. } => EditError::Internal(anyhow!(err)),
        })
    }

    /// The file's bytes, `None` when it does not exist.
    pub(super) fn read(&self) -> Result<Option<Vec<u8>>, EditError> {
        read_for_edit(&self.folder, &self.name, &self.path)
    }

    /// Checks that `content` reads as a config and publishes it, unless the file already holds
    /// exactly that.
    pub(super) fn write_checked(
        &self,
        found: Option<&[u8]>,
        content: Vec<u8>,
    ) -> Result<Written, EditError> {
        let file = parse_written(&self.path, &content)?;
        let warnings = file.connections().warnings;
        if found != Some(content.as_slice()) {
            self.publish(&content)?;
        }
        Ok(Written {
            file,
            content: ContentId::of(&content),
            warnings,
        })
    }

    /// Replaces the file with `content` through a private staging folder in the locked folder
    /// ([`Folder::replace`]). A failure leaves the old file as it was and names its step.
    fn publish(&self, content: &[u8]) -> Result<(), EditError> {
        self.folder
            .replace(&self.name, content)
            .map_err(|err| match err {
                ReplaceError::Unprotectable { location } => EditError::Unprotectable { location },
                err @ ReplaceError::Failed { .. } => EditError::Internal(
                    anyhow!(err).context(format!("Writing {}", self.path.display())),
                ),
            })
    }
}

/// [`EditError::Unprotectable`] for such a location, `other` for the rest.
pub(super) fn unprotectable_or(
    other: impl Fn(io::Error) -> EditError,
) -> impl Fn(PrivateFileError) -> EditError {
    move |err| match err {
        PrivateFileError::Unprotectable { location } => EditError::Unprotectable { location },
        PrivateFileError::Io(err) => other(err),
    }
}

/// Takes the config lock: `config.toml.lock` beside the (resolved) file, waiting up to 5 s for
/// another writer.
pub(super) fn lock(path: &Path) -> Result<Locked, EditError> {
    let (folder, path) = open_parent(path)?;
    lock_in(folder, path)
}

/// The lock in an open folder, for a writer that already works in it.
pub(super) fn lock_in(folder: Folder, path: PathBuf) -> Result<Locked, EditError> {
    lock_with(folder, path, &|file: &File| file.try_lock(), lock_wait())
}

/// The resolved file and its folder, held open.
pub(super) fn open_parent(path: &Path) -> Result<(Folder, PathBuf), EditError> {
    let path = resolve(path)?;
    let parent = match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    let folder = open_folder(parent).map_err(|err| {
        EditError::Internal(anyhow!(err).context(format!("Opening {}", parent.display())))
    })?;
    Ok((folder, path))
}

/// Only contention is retried; any other lock error is reported as such.
fn lock_with(
    folder: Folder,
    path: PathBuf,
    try_lock: TryLock,
    wait: Duration,
) -> Result<Locked, EditError> {
    let name = file_name(&path)?;
    let lock_name = format!("{name}.lock");
    let lock_path = path.with_file_name(&lock_name);
    let file = folder.open_lock(&lock_name).map_err(|err| {
        EditError::Internal(anyhow!(err).context(format!("Opening {}", lock_path.display())))
    })?;
    let deadline = Instant::now() + wait;
    loop {
        match try_lock(&file) {
            Ok(()) => {
                return Ok(Locked {
                    folder,
                    name,
                    path,
                    _lock: file,
                });
            }
            Err(fs::TryLockError::WouldBlock) if Instant::now() < deadline => {
                std::thread::sleep(LOCK_RETRY);
            }
            Err(fs::TryLockError::WouldBlock) => return Err(EditError::Busy),
            Err(fs::TryLockError::Error(err)) => {
                return Err(EditError::Internal(
                    anyhow!(err).context(format!("Locking {}", lock_path.display())),
                ));
            }
        }
    }
}

pub(super) fn file_name(path: &Path) -> Result<String, EditError> {
    path.file_name()
        .and_then(|name| name.to_str())
        .map(str::to_string)
        .ok_or_else(|| EditError::Internal(anyhow!("{} is not a file name", path.display())))
}

/// A link is followed to its target, which is replaced while the link stays; its folder is
/// created when missing.
pub(super) fn resolve(path: &Path) -> Result<PathBuf, EditError> {
    let is_link = fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_symlink());
    let path = if is_link {
        fs::canonicalize(path).map_err(|err| {
            EditError::Internal(if err.kind() == io::ErrorKind::NotFound {
                anyhow!("{} links to a file that does not exist", path.display())
            } else {
                anyhow!(err).context(format!("Resolving {}", path.display()))
            })
        })?
    } else {
        path.to_path_buf()
    };
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        && !parent.exists()
    {
        create_private_folder(parent).map_err(|err| {
            EditError::Internal(anyhow!(err).context(format!("Creating {}", parent.display())))
        })?;
    }
    Ok(path)
}

/// How long a writer of a shared file (settings, cache) waits for another one.
pub(crate) fn lock_wait() -> Duration {
    lock_wait_from(std::env::var(LOCK_WAIT_VARIABLE).ok().as_deref())
}

/// The variable can only shorten the wait.
fn lock_wait_from(value: Option<&str>) -> Duration {
    value
        .and_then(|value| value.parse::<u64>().ok())
        .map_or(LOCK_WAIT, |millis| {
            Duration::from_millis(millis).min(LOCK_WAIT)
        })
}

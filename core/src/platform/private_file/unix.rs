//! Folders and files on macOS and Linux, through descriptors: `openat`/`mkdirat` relative to the
//! folder opened once, `renameat` between the two. What differs per system (which file systems
//! keep permissions, ACLs) is in the `macos` and `linux` modules.

use std::{
    ffi::{CString, OsStr},
    fs::{self, File},
    io::{self, Read},
    os::{
        fd::{AsFd, BorrowedFd, OwnedFd},
        unix::fs::DirBuilderExt,
    },
    path::{Path, PathBuf},
};

use rustix::{
    fs::{
        AtFlags, CWD, Dir, FileType, Mode, OFlags, fchmod, fstat, fsync, mkdirat, openat, renameat,
        statat, unlinkat,
    },
    io::{Errno, retry_on_intr},
    process::{geteuid, umask},
};

#[cfg(target_os = "linux")]
use super::linux as os;
#[cfg(target_os = "macos")]
use super::macos as os;
use super::{OwnerOnly, PrivateFileError, staging_name};

/// How often a staging folder is created again when its name was taken or something appeared
/// in it before it was verified.
const ATTEMPTS: usize = 8;
/// How often creating the lock file is tried again after a spurious ENOENT.
const LOCK_CREATE_RETRIES: usize = 8;
/// How deep removing a staging folder goes into folders an editor made inside.
const REMOVE_DEPTH: usize = 8;

const OPEN_FLAGS: OFlags = OFlags::NOFOLLOW.union(OFlags::CLOEXEC);
const READ_FLAGS: OFlags = OFlags::RDONLY.union(OPEN_FLAGS);
const FILE_MODE: Mode = Mode::from_raw_mode(0o600);
const FOLDER_MODE: Mode = Mode::from_raw_mode(0o700);

pub(super) struct Folder {
    fd: OwnedFd,
    path: PathBuf,
}

pub(super) fn open_folder(path: &Path) -> io::Result<Folder> {
    let path = fs::canonicalize(path)?;
    let fd = open_dir(CWD, &path)?;
    Ok(Folder { fd, path })
}

impl Folder {
    pub(super) fn open_lock(&self, name: &str) -> io::Result<File> {
        let flags = OFlags::RDWR | OFlags::CREATE | OPEN_FLAGS;
        let open = || openat(&self.fd, name, flags, FILE_MODE);
        // macOS (APFS, Darwin 25) can fail one of two `openat(O_CREAT)` calls that create the
        // same name at once with ENOENT. A few tries ride that out; a folder that really was
        // removed keeps failing and is reported.
        let mut opened = open();
        for _ in 0..LOCK_CREATE_RETRIES {
            match opened {
                Err(Errno::NOENT) => opened = open(),
                _ => break,
            }
        }
        Ok(File::from(opened?))
    }

    pub(super) fn read(&self, name: &str) -> io::Result<Option<Vec<u8>>> {
        let mut file = match openat(&self.fd, name, READ_FLAGS, Mode::empty()) {
            Ok(fd) => File::from(fd),
            Err(Errno::NOENT) => return Ok(None),
            Err(err) => return Err(err.into()),
        };
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)?;
        Ok(Some(bytes))
    }

    pub(super) fn read_owner_only(&self, name: &str) -> io::Result<Option<OwnerOnly>> {
        // Non-blocking, so a FIFO planted under the name cannot hold the open.
        let mut file = match openat(&self.fd, name, READ_FLAGS | OFlags::NONBLOCK, Mode::empty()) {
            Ok(fd) => File::from(fd),
            Err(Errno::NOENT) => return Ok(None),
            Err(err) => return Err(err.into()),
        };
        let stat = fstat(&file)?;
        let private = FileType::from_raw_mode(stat.st_mode) == FileType::RegularFile
            && stat.st_uid == geteuid().as_raw()
            && stat.st_mode & 0o077 == 0
            && !os::has_acl(file.as_fd())?;
        if !private {
            return Ok(Some(OwnerOnly::Exposed));
        }
        let size = usize::try_from(stat.st_size).unwrap_or(0);
        let mut bytes = Vec::with_capacity(size.saturating_add(1));
        file.read_to_end(&mut bytes)?;
        Ok(Some(OwnerOnly::Private(bytes)))
    }

    pub(super) fn check_private(&self) -> Result<(), PrivateFileError> {
        if !folder_is_private(self.fd.as_fd())? {
            return Err(PrivateFileError::Unprotectable {
                location: self.path.clone(),
            });
        }
        os::check_file_system(self.fd.as_fd(), &self.path)
    }

    pub(super) fn staging(&self, target_name: &str) -> Result<Staging, PrivateFileError> {
        let unprotectable = || PrivateFileError::Unprotectable {
            location: self.path.clone(),
        };
        self.check_private()?;

        for _ in 0..ATTEMPTS {
            let folder_name = staging_name(target_name);
            match mkdirat(&self.fd, &folder_name, FOLDER_MODE) {
                Ok(()) => {}
                Err(Errno::EXIST) => continue,
                Err(err) => return Err(PrivateFileError::Io(err.into())),
            }
            let folder = open_dir(self.fd.as_fd(), &folder_name)?;
            let staging = Staging {
                path: self.path.join(&folder_name),
                parent: self.fd.try_clone()?,
                folder,
                folder_name,
                target_name: target_name.to_owned(),
                keep: false,
            };
            // Empty until verified, so nothing secret can leak in between; something another
            // account created meanwhile is found below and the folder is discarded.
            fchmod(&staging.folder, FOLDER_MODE).map_err(io::Error::from)?;
            if os::clear_acl(staging.folder.as_fd()).is_err()
                || !owned_with_mode(staging.folder.as_fd(), FOLDER_MODE)?
                || os::has_acl(staging.folder.as_fd())?
            {
                return Err(unprotectable());
            }
            let mut names = Vec::new();
            entries(staging.folder.as_fd(), &mut names)?;
            if !names.is_empty() {
                continue;
            }
            return Ok(staging);
        }
        Err(io::Error::other("Could not create a private folder").into())
    }
}

pub(super) struct Staging {
    parent: OwnedFd,
    folder: OwnedFd,
    folder_name: String,
    target_name: String,
    path: PathBuf,
    keep: bool,
}

impl Staging {
    pub(super) fn create(&self, name: &str) -> io::Result<File> {
        let file = File::from(openat(
            &self.folder,
            name,
            OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OPEN_FLAGS,
            FILE_MODE,
        )?);
        fchmod(&file, FILE_MODE)?;
        if !owned_with_mode(file.as_fd(), FILE_MODE)? || os::has_acl(file.as_fd())? {
            return Err(io::Error::other(format!(
                "{} cannot be kept private",
                self.path.display()
            )));
        }
        Ok(file)
    }

    pub(super) fn open(&self, name: &str) -> io::Result<File> {
        let fd = openat(&self.folder, name, READ_FLAGS, Mode::empty())?;
        Ok(File::from(fd))
    }

    /// Nothing holds a created file here.
    pub(super) fn release(&self, _name: &str) {}

    pub(super) fn publish(&self, name: &str) -> io::Result<()> {
        renameat(&self.folder, name, &self.parent, &self.target_name)?;
        // Best effort: makes the rename itself durable.
        let _ = fsync(&self.parent);
        Ok(())
    }

    pub(super) fn path(&self) -> &Path {
        &self.path
    }

    pub(super) fn keep(mut self) -> PathBuf {
        self.keep = true;
        self.path.clone()
    }
}

impl Drop for Staging {
    /// Empties the folder through its handle, then removes its name from the parent only while
    /// that name still is this folder. A folder moved away meanwhile is left empty where it is.
    fn drop(&mut self) {
        if self.keep {
            return;
        }
        remove_entries(self.folder.as_fd(), REMOVE_DEPTH);
        let at_name = statat(&self.parent, &self.folder_name, AtFlags::SYMLINK_NOFOLLOW);
        let folder = fstat(&self.folder);
        if let (Ok(at_name), Ok(folder)) = (at_name, folder)
            && at_name.st_dev == folder.st_dev
            && at_name.st_ino == folder.st_ino
        {
            let _ = unlinkat(&self.parent, &self.folder_name, AtFlags::REMOVEDIR);
        }
    }
}

pub(super) fn open_owned_input(path: &Path) -> io::Result<Option<File>> {
    // A FIFO under the settings name cannot hold the open.
    let file = File::from(retry_on_intr(|| {
        openat(CWD, path, READ_FLAGS | OFlags::NONBLOCK, Mode::empty())
    })?);
    let stat = fstat(&file)?;
    if FileType::from_raw_mode(stat.st_mode) != FileType::RegularFile
        || stat.st_uid != geteuid().as_raw()
        || stat.st_mode & 0o022 != 0
        || os::acl_grants_others_write(file.as_fd())?
    {
        return Ok(None);
    }
    Ok(Some(file))
}

pub(super) fn owned_by_user(file: &fs::File) -> io::Result<bool> {
    Ok(fstat(file)?.st_uid == geteuid().as_raw())
}

pub(super) fn readable_by_others(path: &Path) -> io::Result<bool> {
    use std::os::unix::fs::MetadataExt;
    let meta = fs::metadata(path)?;
    Ok(meta.mode() & 0o044 != 0 || os::acl_grants_read(path)?)
}

pub(super) fn private_command(program: &OsStr) -> std::process::Command {
    use std::os::unix::process::CommandExt;
    let mut command = std::process::Command::new(program);
    // Runs in the child between fork and exec; `umask` is async-signal-safe.
    unsafe {
        command.pre_exec(|| {
            umask(Mode::from_raw_mode(0o077));
            Ok(())
        });
    }
    command
}

pub(super) fn create_private_folder(folder: &Path) -> io::Result<()> {
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(folder)
}

/// Owned by the current user or root, and no other account may create, rename or delete
/// entries in it.
fn folder_is_private(folder: BorrowedFd) -> io::Result<bool> {
    let stat = fstat(folder)?;
    let owner = stat.st_uid;
    let owned = owner == geteuid().as_raw() || owner == 0;
    Ok(owned && stat.st_mode & 0o022 == 0 && !os::acl_grants_others_write(folder)?)
}

fn owned_with_mode(fd: BorrowedFd, mode: Mode) -> io::Result<bool> {
    let stat = fstat(fd)?;
    Ok(stat.st_uid == geteuid().as_raw() && stat.st_mode & 0o7777 == mode.as_raw_mode())
}

fn open_dir(at: BorrowedFd, path: impl rustix::path::Arg) -> io::Result<OwnedFd> {
    Ok(openat(
        at,
        path,
        READ_FLAGS | OFlags::DIRECTORY,
        Mode::empty(),
    )?)
}

/// Removes everything in `folder` through descriptors; folders inside up to `depth` levels.
fn remove_entries(folder: BorrowedFd, depth: usize) {
    // Collect before changing the directory. Even a partial scan gives us names to remove.
    let mut names = Vec::new();
    let _ = entries(folder, &mut names);
    for entry in names {
        if unlinkat(folder, &entry, AtFlags::empty()).is_ok() {
            continue;
        }
        if depth > 0
            && let Ok(inner) = open_dir(folder, &entry)
        {
            remove_entries(inner.as_fd(), depth - 1);
            let _ = unlinkat(folder, &entry, AtFlags::REMOVEDIR);
        }
    }
}

/// The names in a folder, without `.` and `..`.
fn entries(folder: BorrowedFd, names: &mut Vec<CString>) -> io::Result<()> {
    let fd = folder.try_clone_to_owned()?;
    #[cfg(test)]
    assert!(rustix::io::fcntl_getfd(&fd)?.contains(rustix::io::FdFlags::CLOEXEC));
    let mut dir = Dir::new(fd)?;
    // A duplicate shares the read position; start from the beginning.
    dir.rewind();
    for entry in dir {
        let entry = entry?;
        let name = entry.file_name();
        if name != c"." && name != c".." {
            names.push(name.to_owned());
        }
    }
    Ok(())
}

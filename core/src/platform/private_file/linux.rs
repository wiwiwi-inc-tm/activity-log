//! Linux: file systems known to enforce permissions locally, and POSIX ACLs removed and checked
//! through their extended attributes.

use std::{ffi::CStr, io, os::fd::BorrowedFd, path::Path};

use rustix::{
    fs::{fgetxattr_query, fremovexattr, fstatfs},
    io::Errno,
};

use super::{PrivateFileError, linux_enforces_permissions};

const ACCESS_ACL: &CStr = c"system.posix_acl_access";
const DEFAULT_ACL: &CStr = c"system.posix_acl_default";

pub(super) fn check_file_system(
    folder: BorrowedFd,
    location: &Path,
) -> Result<(), PrivateFileError> {
    let stat = fstatfs(folder).map_err(io::Error::from)?;
    // The magic numbers fit in 32 bits; `f_type`'s width differs between architectures.
    if linux_enforces_permissions(stat.f_type as u32) {
        Ok(())
    } else {
        Err(PrivateFileError::Unprotectable {
            location: location.to_path_buf(),
        })
    }
}

/// Removes the ACLs a parent's default ACL gave the folder.
pub(super) fn clear_acl(fd: BorrowedFd) -> io::Result<()> {
    for name in [ACCESS_ACL, DEFAULT_ACL] {
        if let Err(err) = fremovexattr(fd, name)
            && !absent(err)
        {
            return Err(err.into());
        }
    }
    Ok(())
}

pub(super) fn has_acl(fd: BorrowedFd) -> io::Result<bool> {
    for name in [ACCESS_ACL, DEFAULT_ACL] {
        match fgetxattr_query(fd, name) {
            Ok(_) => return Ok(true),
            Err(err) if absent(err) => continue,
            Err(err) => return Err(err.into()),
        }
    }
    Ok(false)
}

/// With a POSIX ACL the group bits of the mode are its mask, which bounds every named user and
/// group, so the mode check already covers them.
pub(super) fn acl_grants_others_write(_folder: BorrowedFd) -> io::Result<bool> {
    Ok(false)
}

/// As for writing: the mode's group bits bound every ACL entry.
pub(super) fn acl_grants_read(_file: BorrowedFd) -> io::Result<bool> {
    Ok(false)
}

/// No such attribute, or a file system without them, where the mode is authoritative.
fn absent(err: Errno) -> bool {
    // `ENOTSUP` is `EOPNOTSUPP` on Linux.
    matches!(err, Errno::NODATA | Errno::NOTSUP)
}

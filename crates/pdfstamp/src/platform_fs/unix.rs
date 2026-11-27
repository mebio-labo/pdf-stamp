use std::fs::{self, File, Metadata, OpenOptions};
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

#[cfg(target_os = "macos")]
use std::ffi::CString;
#[cfg(target_os = "macos")]
use std::mem::MaybeUninit;
#[cfg(target_os = "macos")]
use std::os::fd::AsRawFd;

use super::CommitError;

#[derive(PartialEq, Eq)]
pub(crate) struct FileId {
    device: u64,
    inode: u64,
}

pub(crate) fn drive_relative(_: &Path) -> bool {
    false
}

pub(crate) fn absolute_path(path: &Path, base: Option<&Path>) -> io::Result<PathBuf> {
    if path.is_absolute() {
        return Ok(path.to_owned());
    }
    // Keep dot components so that the kernel resolves them after following symlinks.
    base.map(|base| base.join(path))
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "相対パスの基準がありません。"))
}

pub(crate) fn has_file_name(path: &Path) -> bool {
    let last = path
        .as_os_str()
        .as_bytes()
        .rsplit(|&byte| byte == b'/')
        .next();
    last.is_some_and(|name| !matches!(name, b"" | b"." | b".."))
}

pub(crate) fn open_input(path: &Path) -> io::Result<File> {
    // Without O_NONBLOCK, opening a FIFO for reading can wait for a writer indefinitely.
    OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(path)
}

pub(crate) fn is_regular_input(_: &File, metadata: &Metadata) -> bool {
    metadata.is_file()
}

fn file_id(metadata: &Metadata) -> FileId {
    FileId {
        device: metadata.dev(),
        inode: metadata.ino(),
    }
}

pub(crate) fn input_id(_: &File, metadata: &Metadata) -> io::Result<FileId> {
    Ok(file_id(metadata))
}

pub(crate) fn output_id(_: &Path, metadata: &Metadata) -> io::Result<FileId> {
    Ok(file_id(metadata))
}

#[cfg(target_os = "macos")]
pub(crate) fn trusted_input(file: &File) -> bool {
    let mut info = MaybeUninit::uninit();
    // SAFETY: The live descriptor is borrowed from file and info can hold one statfs.
    let result = unsafe { libc::fstatfs(file.as_raw_fd(), info.as_mut_ptr()) };
    // SAFETY: A successful call initializes info before it is inspected.
    result == 0 && trusted_filesystem(&unsafe { info.assume_init() })
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn trusted_input(_: &File) -> bool {
    false
}

#[cfg(target_os = "macos")]
pub(crate) fn trusted_output(parent: &Path, path: &Path, is_link: bool) -> bool {
    trusted_at(parent) && (!is_link || trusted_at(path))
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn trusted_output(_: &Path, _: &Path, _: bool) -> bool {
    false
}

#[cfg(target_os = "macos")]
fn trusted_at(path: &Path) -> bool {
    let Ok(path) = c_path(path) else { return false };
    let mut info = MaybeUninit::uninit();
    // SAFETY: path is NUL-terminated and info can hold one statfs.
    let result = unsafe { libc::statfs(path.as_ptr(), info.as_mut_ptr()) };
    // SAFETY: A successful call initializes info before it is inspected.
    result == 0 && trusted_filesystem(&unsafe { info.assume_init() })
}

#[cfg(target_os = "macos")]
fn trusted_filesystem(info: &libc::statfs) -> bool {
    let name = info.f_fstypename.map(|byte| byte as u8);
    let name = name.split(|&byte| byte == 0).next();
    info.f_flags & libc::MNT_LOCAL as u32 != 0 && matches!(name, Some(b"apfs" | b"hfs"))
}

pub(crate) fn commit(from: &Path, to: &Path, overwrite: bool) -> Result<(), CommitError> {
    if overwrite {
        return fs::rename(from, to).map_err(CommitError::Write);
    }
    #[cfg(target_os = "macos")]
    match rename_exclusive(from, to) {
        Ok(()) => return Ok(()),
        Err(error) if unsupported(&error) => {}
        Err(error) => return Err(exclusive_error(error)),
    }
    // Creating the destination hard link is the commit point. The old name can be cleaned
    // up best effort because a failure to remove it cannot undo the successful save.
    fs::hard_link(from, to).map_err(exclusive_error)?;
    let _ = fs::remove_file(from);
    Ok(())
}

#[cfg(target_os = "macos")]
fn c_path(path: &Path) -> io::Result<CString> {
    CString::new(path.as_os_str().as_bytes()).map_err(io::Error::other)
}

#[cfg(target_os = "macos")]
fn rename_exclusive(from: &Path, to: &Path) -> io::Result<()> {
    let from = c_path(from)?;
    let to = c_path(to)?;
    // SAFETY: Both paths are live NUL-terminated strings.
    if unsafe { libc::renamex_np(from.as_ptr(), to.as_ptr(), libc::RENAME_EXCL) } == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

fn unsupported(error: &io::Error) -> bool {
    error
        .raw_os_error()
        .is_some_and(|code| [libc::ENOTSUP, libc::EOPNOTSUPP, libc::ENOSYS].contains(&code))
}

fn exclusive_error(error: io::Error) -> CommitError {
    if error.raw_os_error() == Some(libc::EEXIST) {
        CommitError::Exists
    } else if unsupported(&error) {
        CommitError::Unsupported(error)
    } else {
        CommitError::Write(error)
    }
}

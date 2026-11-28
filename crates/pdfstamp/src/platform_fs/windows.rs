use std::ffi::OsString;
use std::fs::{File, Metadata, OpenOptions};
use std::io;
use std::mem::MaybeUninit;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::{Component, Path, PathBuf, Prefix};

use windows_sys::Win32::Foundation::{ERROR_ALREADY_EXISTS, ERROR_FILE_EXISTS};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_FLAG_BACKUP_SEMANTICS, FILE_ID_INFO, FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE,
    FILE_SHARE_READ, FILE_SHARE_WRITE, FILE_TYPE_DISK, FileIdInfo, GetFileInformationByHandleEx,
    GetFileType, MOVEFILE_REPLACE_EXISTING, MoveFileExW,
};

use super::CommitError;

#[derive(PartialEq, Eq)]
pub(crate) struct FileId {
    volume: u64,
    id: [u8; 16],
}

pub(crate) fn drive_relative(path: &Path) -> bool {
    matches!(prefix(path), Some(Prefix::Disk(_))) && !path.has_root()
}

fn prefix(path: &Path) -> Option<Prefix<'_>> {
    match path.components().next()? {
        Component::Prefix(prefix) => Some(prefix.kind()),
        _ => None,
    }
}

pub(crate) fn absolute_path(path: &Path, base: Option<&Path>) -> io::Result<PathBuf> {
    let path = if path.is_absolute() {
        path.to_owned()
    } else {
        // Path::join preserves the drive or UNC share for a rooted path without a prefix.
        base.ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, "相対パスの基準がありません。")
        })?
        .join(path)
    };
    // For non-verbatim paths Windows absolute uses GetFullPathNameW. Pass it an absolute path
    // so it cannot consult a working directory that changed after the initial snapshot.
    let full = std::path::absolute(path)?;
    match prefix(&full) {
        Some(Prefix::Disk(_)) => {
            let mut extended = OsString::from(r"\\?\");
            extended.push(full.as_os_str());
            Ok(extended.into())
        }
        Some(Prefix::UNC(..)) => {
            let mut extended = OsString::from(r"\\?\UNC\");
            let tail: Vec<u16> = full.as_os_str().encode_wide().skip(2).collect();
            extended.push(OsString::from_wide(&tail));
            Ok(extended.into())
        }
        _ => Ok(full),
    }
}

pub(crate) fn has_file_name(path: &Path) -> bool {
    let bytes = path.as_os_str().as_encoded_bytes();
    let last = bytes.rsplit(|&byte| matches!(byte, b'/' | b'\\')).next();
    path.file_name().is_some() && last.is_some_and(|name| !matches!(name, b"" | b"." | b".."))
}

pub(crate) fn open_input(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(path)
}

pub(crate) fn is_regular_input(file: &File, metadata: &Metadata) -> bool {
    // SAFETY: The File keeps the handle live for the query.
    let kind = unsafe { GetFileType(file.as_raw_handle()) };
    kind == FILE_TYPE_DISK && metadata.is_file()
}

pub(crate) fn input_id(file: &File, _: &Metadata) -> io::Result<FileId> {
    file_id(file)
}

pub(crate) fn output_id(path: &Path, _: &Metadata) -> io::Result<FileId> {
    let handle = OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)?;
    file_id(&handle)
}

fn file_id(file: &File) -> io::Result<FileId> {
    let mut info = MaybeUninit::<FILE_ID_INFO>::uninit();
    // SAFETY: file borrows a live handle and info has the size required by FileIdInfo.
    let result = unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            FileIdInfo,
            info.as_mut_ptr().cast(),
            size_of::<FILE_ID_INFO>() as u32,
        )
    };
    if result == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: The successful call initialized the structure.
    let info = unsafe { info.assume_init() };
    let id = info.FileId.Identifier;
    if id == [0; 16] {
        return Err(io::Error::other("ファイル識別情報がすべて0です。"));
    }
    Ok(FileId {
        volume: info.VolumeSerialNumber,
        id,
    })
}

// The shared input handle prevents replacement through other aliases on Windows.
pub(crate) fn trusted_input(_: &File) -> bool {
    true
}

pub(crate) fn trusted_output(_: &Path, _: &Path, _: bool) -> bool {
    true
}

pub(crate) fn commit(from: &Path, to: &Path, overwrite: bool) -> Result<(), CommitError> {
    let from = wide_path(from).map_err(CommitError::Write)?;
    let to = wide_path(to).map_err(CommitError::Write)?;
    let flags = if overwrite {
        MOVEFILE_REPLACE_EXISTING
    } else {
        0
    };
    // SAFETY: Both paths are NUL-terminated and live during the call.
    if unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), flags) } != 0 {
        return Ok(());
    }
    let error = io::Error::last_os_error();
    if !overwrite
        && error
            .raw_os_error()
            .is_some_and(|code| matches!(code as u32, ERROR_ALREADY_EXISTS | ERROR_FILE_EXISTS))
    {
        Err(CommitError::Exists)
    } else {
        Err(CommitError::Write(error))
    }
}

fn wide_path(path: &Path) -> io::Result<Vec<u16>> {
    let mut wide: Vec<u16> = path.as_os_str().encode_wide().collect();
    if wide.contains(&0) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "パスに NUL が含まれています。",
        ));
    }
    wide.push(0);
    Ok(wide)
}

#[cfg(test)]
pub(crate) fn short_path_name(path: &Path) -> io::Result<PathBuf> {
    use windows_sys::Win32::Storage::FileSystem::GetShortPathNameW;

    let wide = wide_path(path)?;
    // SAFETY: wide is NUL terminated. A null output queries the required size.
    let length = unsafe { GetShortPathNameW(wide.as_ptr(), std::ptr::null_mut(), 0) };
    if length == 0 {
        return Err(io::Error::last_os_error());
    }
    let mut short = vec![0; length as usize];
    // SAFETY: The output buffer contains the number of u16 units specified in length.
    let actual = unsafe { GetShortPathNameW(wide.as_ptr(), short.as_mut_ptr(), length) };
    if actual == 0 {
        return Err(io::Error::last_os_error());
    }
    if actual >= length {
        return Err(io::Error::other("短いファイル名の長さが変わりました。"));
    }
    Ok(OsString::from_wide(&short[..actual as usize]).into())
}

#[cfg(test)]
mod tests {
    use super::{absolute_path, drive_relative};
    use std::path::Path;

    #[test]
    fn resolves_relative_paths_against_the_explicit_drive_or_share() {
        for (base, path, expected) in [
            (r"C:\folder\sub", r"..//out.pdf", r"\\?\C:\folder\out.pdf"),
            (r"C:\folder\sub", r"\out.pdf", r"\\?\C:\out.pdf"),
            (
                r"\\host\share\folder",
                r"\out.pdf",
                r"\\?\UNC\host\share\out.pdf",
            ),
        ] {
            let actual = absolute_path(Path::new(path), Some(Path::new(base))).unwrap();
            assert_eq!(actual.as_os_str(), expected);
        }
    }

    #[test]
    fn recognizes_drive_relative_paths_and_preserves_verbatim_paths() {
        assert!(drive_relative(Path::new(r"C:out.pdf")));
        assert!(!drive_relative(Path::new(r"C:\out.pdf")));
        assert!(!drive_relative(Path::new(r"\out.pdf")));
        let verbatim = r"\\?\C:\folder\..\out.pdf";
        assert_eq!(
            absolute_path(Path::new(verbatim), None)
                .unwrap()
                .as_os_str(),
            verbatim
        );
    }
}

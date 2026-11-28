use std::env;
use std::ffi::{CStr, OsStr, c_char};
use std::io;
use std::path::{Path, PathBuf};
use std::ptr;

use crate::output::ClientError;

const ABI_VERSION: u32 = 1;
const VERSION: &str = env!("CARGO_PKG_VERSION");

type AbiVersion = unsafe extern "C" fn() -> u32;
type LibraryVersion = unsafe extern "C" fn() -> *const c_char;
type Process = unsafe extern "C" fn(*const c_char, *mut *mut c_char) -> i32;
type ListFonts = unsafe extern "C" fn(*mut *mut c_char) -> i32;
type FreeString = unsafe extern "C" fn(*mut c_char);

pub(crate) struct Library {
    process: Process,
    list_fonts: ListFonts,
    free_string: FreeString,
    _handle: libloading::Library,
}

pub(crate) struct Reply {
    pub(crate) code: i32,
    pub(crate) json: Option<String>,
}

impl Library {
    pub(crate) fn open() -> Result<Self, ClientError> {
        let executable = env::current_exe().map_err(|error| {
            ClientError::LibraryLoadFailed(format!("実行ファイルの場所を取得できません。{error}"))
        })?;
        let macos = cfg!(target_os = "macos");
        let executable = if macos {
            executable
                .canonicalize()
                .map_err(|error| loading_error(&executable, error))?
        } else {
            executable
        };
        let name = libloading::library_filename("pdfstamp");
        let path = path_for_executable(&executable, &name, macos)
            .ok_or_else(|| loading_error(&executable, "ライブラリの絶対パスを取得できません。"))?;
        Self::open_at(&path)
    }

    fn open_at(path: &Path) -> Result<Self, ClientError> {
        if let Err(error) = path.metadata() {
            return Err(
                if matches!(
                    error.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
                ) {
                    ClientError::LibraryNotFound(path.to_owned())
                } else {
                    loading_error(path, error)
                },
            );
        }

        // SAFETY: The loader receives the absolute path of the installed application library.
        let handle = unsafe { load_native(path) }.map_err(|error| loading_error(path, error))?;
        // SAFETY: Symbols are fetched using the public C signatures. The two version
        // functions keep the same signatures across ABI versions.
        let (process, list_fonts, free_string) = unsafe {
            let abi: AbiVersion = *handle
                .get(b"pdfstamp_abi_version\0")
                .map_err(|error| loading_error(path, error))?;
            let version: LibraryVersion = *handle
                .get(b"pdfstamp_library_version\0")
                .map_err(|error| loading_error(path, error))?;
            let abi = abi();
            let version = version();
            let version = (!version.is_null()).then(|| CStr::from_ptr(version));
            check_versions(path, abi, version)?;
            (
                *handle
                    .get(b"pdfstamp_process\0")
                    .map_err(|error| loading_error(path, error))?,
                *handle
                    .get(b"pdfstamp_list_fonts\0")
                    .map_err(|error| loading_error(path, error))?,
                *handle
                    .get(b"pdfstamp_free_string\0")
                    .map_err(|error| loading_error(path, error))?,
            )
        };
        Ok(Self {
            process,
            list_fonts,
            free_string,
            _handle: handle,
        })
    }

    pub(crate) fn process(&self, request: &CStr) -> Reply {
        // SAFETY: request is a live C string and call provides writable storage for the result.
        self.call(|out| unsafe { (self.process)(request.as_ptr(), out) })
    }

    pub(crate) fn fonts(&self) -> Reply {
        // SAFETY: call provides writable storage for the result.
        self.call(|out| unsafe { (self.list_fonts)(out) })
    }

    fn call(&self, invoke: impl FnOnce(*mut *mut c_char) -> i32) -> Reply {
        let mut out = ptr::null_mut();
        let code = invoke(&mut out);
        let json = if out.is_null() {
            None
        } else {
            // SAFETY: The C API returns an owned NUL-terminated result. Copy it before freeing it
            // with the same library and before attempting UTF-8 decoding.
            let bytes = unsafe { CStr::from_ptr(out) }.to_bytes().to_vec();
            unsafe { (self.free_string)(out) };
            String::from_utf8(bytes).ok()
        };
        Reply { code, json }
    }
}

fn path_for_executable(executable: &Path, filename: &OsStr, macos: bool) -> Option<PathBuf> {
    if !executable.is_absolute() {
        return None;
    }
    let parent = executable.parent()?;
    if macos
        && parent.file_name() == Some(OsStr::new("MacOS"))
        && let Some(contents) = parent.parent()
        && contents.file_name() == Some(OsStr::new("Contents"))
        && contents.parent().and_then(Path::extension) == Some(OsStr::new("app"))
    {
        return Some(contents.join("Frameworks").join(filename));
    }
    Some(parent.join(filename))
}

fn check_versions(path: &Path, abi: u32, version: Option<&CStr>) -> Result<(), ClientError> {
    if abi == ABI_VERSION && version.is_some_and(|version| version.to_bytes() == VERSION.as_bytes())
    {
        return Ok(());
    }
    let version = version.map_or_else(|| "取得できません".into(), CStr::to_string_lossy);
    Err(ClientError::LibraryVersionMismatch(format!(
        "{}\n想定する版: ABI {ABI_VERSION}、ライブラリ {VERSION}\n実際の版: ABI {abi}、ライブラリ {version}",
        path.display(),
    )))
}

fn loading_error(path: &Path, detail: impl std::fmt::Display) -> ClientError {
    ClientError::LibraryLoadFailed(format!("{}\n{detail}", path.display()))
}

#[cfg(windows)]
unsafe fn load_native(path: &Path) -> Result<libloading::Library, libloading::Error> {
    use libloading::os::windows::{
        LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32, Library,
    };
    // SAFETY: The caller supplies an absolute application library path.
    unsafe {
        Library::load_with_flags(
            path,
            LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
        )
    }
    .map(Into::into)
}

#[cfg(not(windows))]
unsafe fn load_native(path: &Path) -> Result<libloading::Library, libloading::Error> {
    // SAFETY: The caller supplies an absolute application library path.
    unsafe { libloading::Library::new(path) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::CString;

    #[test]
    fn chooses_only_the_expected_directory_for_each_platform() {
        let cases = [
            (
                "/tool/bin/pdf-stamp.exe",
                false,
                "pdfstamp.dll",
                "/tool/bin/pdfstamp.dll",
            ),
            (
                "/project/target/debug/pdf-stamp",
                true,
                "libpdfstamp.dylib",
                "/project/target/debug/libpdfstamp.dylib",
            ),
            (
                "/Applications/PDF Stamp.app/Contents/MacOS/pdf-stamp",
                true,
                "libpdfstamp.dylib",
                "/Applications/PDF Stamp.app/Contents/Frameworks/libpdfstamp.dylib",
            ),
            (
                "/other/App/Contents/MacOS/pdf-stamp",
                true,
                "libpdfstamp.dylib",
                "/other/App/Contents/MacOS/libpdfstamp.dylib",
            ),
        ];
        let root = if cfg!(windows) {
            Path::new(r"C:\")
        } else {
            Path::new("/")
        };
        for (exe, mac, name, expected) in cases {
            let exe = root.join(exe.trim_start_matches('/'));
            let expected = root.join(expected.trim_start_matches('/'));
            assert_eq!(
                path_for_executable(&exe, OsStr::new(name), mac),
                Some(expected)
            );
        }
        assert!(path_for_executable(Path::new("relative"), OsStr::new("pdfstamp"), true).is_none());
    }

    #[test]
    fn checks_both_versions_before_using_the_library() {
        let path = Path::new("/fixture/pdfstamp");
        let version = CString::new(VERSION).unwrap();
        assert!(check_versions(path, ABI_VERSION, Some(&version)).is_ok());
        for (abi, version) in [
            (ABI_VERSION + 1, Some(version.as_c_str())),
            (ABI_VERSION, Some(c"99.0.0")),
            (ABI_VERSION, None),
        ] {
            match check_versions(path, abi, version) {
                Err(ClientError::LibraryVersionMismatch(detail)) => {
                    assert!(detail.contains(&format!("ABI {abi}")));
                    assert!(detail.contains(&path.display().to_string()));
                }
                _ => panic!("expected version mismatch"),
            }
        }
    }
}

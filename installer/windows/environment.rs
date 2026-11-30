use std::ffi::{OsStr, OsString, c_void};
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::Path;
use std::ptr::null_mut;

type Hkey = *mut c_void;
const USER: Hkey = 0x8000_0001u32 as i32 as isize as Hkey;
const MACHINE: Hkey = 0x8000_0002u32 as i32 as isize as Hkey;
const NOT_FOUND: i32 = 2;
const MORE_DATA: i32 = 234;
const REG_SZ: u32 = 1;
const REG_EXPAND_SZ: u32 = 2;
const QUERY_VALUE: u32 = 1;
const SET_VALUE: u32 = 2;
const VIEW_64: u32 = 0x100;
const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\PDF Stamp";
const SYSTEM_ENVIRONMENT: &str = r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment";

#[link(name = "advapi32")]
unsafe extern "system" {
    fn RegOpenKeyExW(
        root: Hkey,
        name: *const u16,
        options: u32,
        access: u32,
        key: *mut Hkey,
    ) -> i32;
    fn RegCloseKey(key: Hkey) -> i32;
    fn RegQueryValueExW(
        key: Hkey,
        name: *const u16,
        reserved: *mut u32,
        kind: *mut u32,
        value: *mut u8,
        size: *mut u32,
    ) -> i32;
    fn RegSetValueExW(
        key: Hkey,
        name: *const u16,
        reserved: u32,
        kind: u32,
        value: *const u8,
        size: u32,
    ) -> i32;
    fn RegDeleteValueW(key: Hkey, name: *const u16) -> i32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CompareStringOrdinal(
        first: *const u16,
        first_length: i32,
        second: *const u16,
        second_length: i32,
        ignore_case: i32,
    ) -> i32;
}

#[link(name = "user32")]
unsafe extern "system" {
    fn SendMessageTimeoutW(
        window: isize,
        message: u32,
        wparam: usize,
        lparam: isize,
        flags: u32,
        timeout: u32,
        result: *mut usize,
    ) -> isize;
}

struct Key(Hkey);

impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: open returns an owned registry handle.
        unsafe { RegCloseKey(self.0) };
    }
}

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain([0]).collect()
}

fn status(code: i32) -> io::Result<()> {
    if code == 0 {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(code))
    }
}

impl Key {
    fn open(root: Hkey, name: &str, access: u32) -> io::Result<Self> {
        let mut key = null_mut();
        // SAFETY: name is NUL-terminated, key points to writable storage, and root is predefined.
        status(unsafe { RegOpenKeyExW(root, wide(name).as_ptr(), 0, access | VIEW_64, &mut key) })?;
        Ok(Self(key))
    }

    fn read(&self, name: &str) -> io::Result<Option<(u32, Vec<u16>)>> {
        let name = wide(name);
        let mut size = 0;
        let mut kind = 0;
        let mut value = Vec::<u16>::new();
        loop {
            let buffer = if value.is_empty() {
                null_mut()
            } else {
                value.as_mut_ptr().cast()
            };
            // SAFETY: size and kind are writable. When buffer is non-null it
            // points to at least the requested number of bytes.
            match unsafe {
                RegQueryValueExW(
                    self.0,
                    name.as_ptr(),
                    null_mut(),
                    &mut kind,
                    buffer,
                    &mut size,
                )
            } {
                NOT_FOUND => return Ok(None),
                MORE_DATA => {}
                0 if !value.is_empty() || size == 0 => break,
                0 => {}
                error => return Err(io::Error::from_raw_os_error(error)),
            }
            value.resize((size as usize).div_ceil(2), 0);
        }
        if !matches!(kind, REG_SZ | REG_EXPAND_SZ) || size % 2 != 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "レジストリの値が文字列ではありません。",
            ));
        }
        value.truncate(size as usize / 2);
        if value.last() == Some(&0) {
            value.pop();
        }
        if value.contains(&0) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "レジストリの文字列に NUL が含まれています。",
            ));
        }
        Ok(Some((kind, value)))
    }

    fn write(&self, name: &str, kind: u32, mut value: Vec<u16>) -> io::Result<()> {
        value.push(0);
        let size = u32::try_from(value.len() * 2).map_err(io::Error::other)?;
        // SAFETY: name is NUL-terminated and value contains size readable bytes.
        status(unsafe {
            RegSetValueExW(
                self.0,
                wide(name).as_ptr(),
                0,
                kind,
                value.as_ptr().cast(),
                size,
            )
        })
    }

    fn delete(&self, name: &str) -> io::Result<()> {
        // SAFETY: self owns a registry handle and name is NUL-terminated.
        status(unsafe { RegDeleteValueW(self.0, wide(name).as_ptr()) })
    }
}

pub fn other_install(system: bool) -> io::Result<OsString> {
    let key = match Key::open(
        if system { USER } else { MACHINE },
        UNINSTALL_KEY,
        QUERY_VALUE,
    ) {
        Ok(key) => key,
        Err(error) if error.raw_os_error() == Some(NOT_FOUND) => return Ok(OsString::new()),
        Err(error) => return Err(error),
    };
    Ok(key
        .read("InstallLocation")?
        .map_or_else(OsString::new, |(_, value)| OsString::from_wide(&value)))
}

fn equals(first: &[u16], second: &[u16]) -> bool {
    if first.is_empty() || second.is_empty() {
        return first == second;
    }
    // SAFETY: both slices are valid UTF-16 buffers of the given lengths.
    unsafe {
        CompareStringOrdinal(
            first.as_ptr(),
            first.len() as i32,
            second.as_ptr(),
            second.len() as i32,
            1,
        ) == 2
    }
}

fn normalized(path: &OsStr) -> Vec<u16> {
    let mut path: Vec<_> = path
        .encode_wide()
        .map(|unit| if unit == 47 { 92 } else { unit })
        .collect();
    while path.last() == Some(&92) {
        path.pop();
    }
    path
}

pub fn same_path(first: &OsStr, second: &OsStr) -> bool {
    equals(&normalized(first), &normalized(second))
}

#[derive(Clone, Copy, PartialEq)]
pub enum PathOwnership {
    Unowned,
    Added,
    Created,
}

pub fn update_path(
    system: bool,
    bin: &Path,
    ownership: PathOwnership,
    enabled: bool,
) -> io::Result<PathOwnership> {
    use PathOwnership::*;
    if (ownership != Unowned) == enabled {
        return Ok(ownership);
    }
    let key = if system {
        Key::open(MACHINE, SYSTEM_ENVIRONMENT, QUERY_VALUE | SET_VALUE)?
    } else {
        Key::open(USER, "Environment", QUERY_VALUE | SET_VALUE)?
    };
    let original = key.read("Path")?;
    let created = original.is_none();
    let (kind, value) = original.unwrap_or((REG_EXPAND_SZ, Vec::new()));
    let bin_wide: Vec<_> = bin.as_os_str().encode_wide().collect();
    if bin_wide.contains(&59) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "PATH に追加するフォルダ名にはセミコロンを使えません。",
        ));
    }
    let mut entries: Vec<&[u16]> = if value.is_empty() {
        Vec::new()
    } else {
        value.split(|unit| *unit == 59).collect()
    };
    if enabled {
        let bin = normalized(bin.as_os_str());
        for entry in &entries {
            let entry = entry
                .strip_prefix(&[34])
                .and_then(|entry| entry.strip_suffix(&[34]))
                .unwrap_or(entry);
            if equals(&normalized(&OsString::from_wide(entry)), &bin) {
                return Ok(Unowned);
            }
        }
        entries.push(&bin_wide);
    } else if let Some(index) = entries.iter().rposition(|entry| *entry == bin_wide) {
        entries.remove(index);
    } else {
        return Ok(Unowned);
    }
    if ownership == Created && entries.is_empty() {
        key.delete("Path")?;
    } else {
        key.write("Path", kind, entries.join(&59))?;
    }
    let environment = wide("Environment");
    // SAFETY: HWND_BROADCAST and WM_SETTINGCHANGE accept a pointer to the
    // NUL-terminated application-defined area name for this system message.
    unsafe {
        SendMessageTimeoutW(
            0xffff,
            0x1a,
            0,
            environment.as_ptr() as isize,
            2,
            1000,
            null_mut(),
        )
    };
    Ok(match (enabled, created) {
        (true, true) => Created,
        (true, false) => Added,
        (false, _) => Unowned,
    })
}

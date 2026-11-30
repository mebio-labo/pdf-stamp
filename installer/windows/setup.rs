// Runs from NSIS's private staging directory. No external runtime is required.
#![deny(unsafe_code)]

#[allow(unsafe_code)]
mod environment;

use std::collections::HashSet;
use std::ffi::OsStr;
use std::fmt::Display;
use std::fs::{self, File, Metadata, OpenOptions};
use std::io;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const MANIFEST: &str = "uninstall-files.txt";
const UNINSTALLER: &str = "uninstall.exe";
const REPARSE_POINT: u32 = 0x400;
const COLLISION: u8 = 2;
const OTHER_SCOPE: u8 = 3;
const PATH_ADDED: u8 = 10;
const PATH_CREATED: u8 = 11;

struct Failure {
    code: u8,
    detail: String,
}

type Result<T> = std::result::Result<T, Failure>;

fn failure(path: &Path, reason: impl Display) -> Failure {
    Failure {
        code: 1,
        detail: format!("{}\r\n{reason}", path.display()),
    }
}

fn utf16_file(path: &Path) -> io::Result<String> {
    let bytes = fs::read(path)?;
    if !bytes.starts_with(&[0xff, 0xfe]) || bytes.len() % 2 != 0 {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "UTF-16LE BOM"));
    }
    // relative_file rejects lines containing replacement characters.
    Ok(String::from_utf16_lossy(
        &bytes[2..]
            .chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .collect::<Vec<_>>(),
    ))
}

fn relative_file(line: &str) -> Option<PathBuf> {
    let mut path = PathBuf::new();
    for part in line.split(['\\', '/']) {
        let stem = part.split('.').next()?.trim_end().to_ascii_uppercase();
        if part.is_empty()
            || part.ends_with([' ', '.'])
            || part.contains(['<', '>', ':', '"', '|', '*', '?', '\u{fffd}'])
            || part.chars().any(char::is_control)
            || matches!(
                stem.as_str(),
                "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
            )
            || ["COM", "LPT"].iter().any(|prefix| {
                stem.strip_prefix(prefix).is_some_and(|suffix| {
                    matches!(
                        suffix,
                        "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                    )
                })
            })
        {
            return None;
        }
        path.push(part);
    }
    Some(path)
}

fn read_manifest(path: &Path, installed: bool) -> Result<Vec<PathBuf>> {
    utf16_file(path)
        .map_err(|error| failure(path, error))?
        .lines()
        .filter_map(|line| match relative_file(line) {
            Some(relative) => Some(Ok(relative)),
            None if installed => None,
            None => Some(Err(failure(path, line))),
        })
        .collect()
}

fn is_link(info: &Metadata) -> bool {
    info.file_attributes() & REPARSE_POINT != 0
}

fn safe_root(root: &Path) -> Result<()> {
    if !root.is_absolute() || root.parent().is_none() {
        return Err(failure(
            root,
            "インストール先のフォルダを指定してください。",
        ));
    }
    match fs::symlink_metadata(root) {
        Ok(info) if is_link(&info) || !info.is_dir() => {
            Err(failure(root, "フォルダがリンクか、ファイルです。"))
        }
        Ok(_) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(failure(root, error)),
    }
}

// A missing component means the final file is absent. A link in a deletion
// path makes the entire path ineligible, even if the link is dangling.
fn inspect(root: &Path, relative: &Path, deleting: bool) -> Result<bool> {
    let mut path = root.to_path_buf();
    let mut components = relative.iter().peekable();
    while let Some(part) = components.next() {
        path.push(part);
        let info = match fs::symlink_metadata(&path) {
            Ok(info) => info,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(error) => return Err(failure(&path, error)),
        };
        if is_link(&info) || (components.peek().is_some() && !info.is_dir()) {
            return if deleting {
                Ok(false)
            } else {
                Err(failure(&path, "配置先にリンクまたはファイルがあります。"))
            };
        }
        if components.peek().is_none() {
            return if info.is_file() {
                Ok(true)
            } else if deleting {
                Ok(false)
            } else {
                Err(failure(&path, "ファイルの配置先にフォルダがあります。"))
            };
        }
    }
    Ok(false)
}

fn same_directory(first: &Path, second: &Path) -> bool {
    if second.as_os_str().is_empty() {
        return false;
    }
    let first = fs::canonicalize(first).unwrap_or_else(|_| first.to_path_buf());
    let second = fs::canonicalize(second).unwrap_or_else(|_| second.to_path_buf());
    environment::same_path(first.as_os_str(), second.as_os_str())
}

fn existing_files(root: &Path, updating: bool) -> Result<Vec<PathBuf>> {
    if !updating {
        return Ok(Vec::new());
    }
    let relative = Path::new(MANIFEST);
    inspect(root, relative, false)?;
    read_manifest(&root.join(relative), true)
}

fn file_key(path: &Path) -> String {
    path.to_string_lossy().to_lowercase()
}

fn check_files(
    root: &Path,
    other: &Path,
    previous: &[PathBuf],
    proposed: &[PathBuf],
    allow_collision: bool,
) -> Result<()> {
    safe_root(root)?;
    if same_directory(root, other) {
        return Err(Failure {
            code: OTHER_SCOPE,
            detail: root.display().to_string(),
        });
    }
    let owned: HashSet<_> = previous.iter().map(|path| file_key(path)).collect();
    let mut collision = None;
    for path in proposed {
        if inspect(root, path, false)? && !owned.contains(&file_key(path)) {
            collision.get_or_insert(path);
        }
    }
    if let Some(path) = collision.filter(|_| !allow_collision) {
        return Err(Failure {
            code: COLLISION,
            detail: root.join(path).display().to_string(),
        });
    }
    Ok(())
}

fn copy_file(source: &Path, destination: &Path) -> Result<()> {
    let parent = destination.parent().expect("destination has a parent");
    fs::create_dir_all(parent).map_err(|error| failure(parent, error))?;
    let mut input = File::open(source).map_err(|error| failure(source, error))?;
    // Rename a new file into place so a hard link cannot overwrite another name's contents.
    for index in 0..100 {
        let temporary = parent.join(format!(
            ".pdf-stamp-setup-{}-{index}.tmp",
            std::process::id()
        ));
        let mut output = match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)
        {
            Ok(output) => output,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(failure(&temporary, error)),
        };
        let copied = io::copy(&mut input, &mut output);
        drop(output);
        let result = copied.and_then(|_| fs::rename(&temporary, destination));
        if let Err(error) = result {
            let _ = fs::remove_file(&temporary);
            return Err(failure(destination, error));
        }
        return Ok(());
    }
    Err(failure(destination, "作業用ファイルを作成できません。"))
}

fn remove_file(root: &Path, relative: &Path) -> Result<()> {
    if !inspect(root, relative, true)? {
        return Ok(());
    }
    let path = root.join(relative);
    match fs::remove_file(&path) {
        Ok(()) => {
            for directory in path.ancestors().skip(1).take_while(|path| *path != root) {
                if fs::remove_dir(directory).is_err() {
                    break;
                }
            }
            Ok(())
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(failure(&path, error)),
    }
}

fn update(
    root: &Path,
    stage: &Path,
    other: &Path,
    updating: bool,
    allow_collision: bool,
) -> Result<()> {
    safe_root(root)?;
    let previous = existing_files(root, updating)?;
    let proposed = read_manifest(&stage.join(MANIFEST), false)?;
    check_files(root, other, &previous, &proposed, allow_collision)?;
    let names: HashSet<_> = proposed.iter().map(|path| file_key(path)).collect();
    for path in &proposed {
        if path != Path::new(MANIFEST) {
            inspect(root, path, false)?;
            copy_file(&stage.join(path), &root.join(path))?;
        }
    }
    for path in previous {
        if !names.contains(&file_key(&path)) {
            remove_file(root, &path)?;
        }
    }
    inspect(root, Path::new(MANIFEST), false)?;
    copy_file(&stage.join(MANIFEST), &root.join(MANIFEST))
}

fn uninstall(root: &Path) -> Result<()> {
    safe_root(root)?;
    let previous = existing_files(root, true)?;
    for path in &previous {
        if ![MANIFEST, UNINSTALLER].contains(&file_key(path).as_str()) {
            remove_file(root, path)?;
        }
    }
    Ok(())
}

fn finish_uninstall(root: &Path) -> Result<()> {
    safe_root(root)?;
    remove_file(root, Path::new(UNINSTALLER))?;
    remove_file(root, Path::new(MANIFEST))?;
    let _ = fs::remove_dir(root);
    Ok(())
}

fn run(stage: &Path, arguments: &[std::ffi::OsString]) -> Result<u8> {
    let [action, scope, root, flag, option] = arguments else {
        return Err(failure(stage, "セットアップの引数が不正です。"));
    };
    let root =
        std::path::absolute(Path::new(root)).map_err(|error| failure(Path::new(root), error))?;
    let system = scope == "system";
    let owned = flag == "1";
    let enabled = option == "1";
    match action.to_str() {
        Some("check" | "install") => {
            safe_root(&root)?;
            let other =
                environment::other_install(system).map_err(|error| failure(&root, error))?;
            let other = Path::new(&other);
            let payload = stage.join("payload");
            if action == "check" {
                let previous = existing_files(&root, owned)?;
                let proposed = read_manifest(&payload.join(MANIFEST), false)?;
                check_files(&root, other, &previous, &proposed, false)?;
            } else {
                update(&root, &payload, other, owned, enabled)?;
            }
        }
        Some("uninstall") => uninstall(&root)?,
        Some("finish-uninstall") => finish_uninstall(&root)?,
        Some("path") => {
            use environment::PathOwnership::*;
            let ownership = match flag.to_str() {
                Some("1") => Added,
                Some("2") => Created,
                _ => Unowned,
            };
            let bin = root.join("bin");
            return Ok(
                match environment::update_path(system, &bin, ownership, enabled)
                    .map_err(|error| failure(&bin, error))?
                {
                    Unowned => 0,
                    Added => PATH_ADDED,
                    Created => PATH_CREATED,
                },
            );
        }
        _ => return Err(failure(stage, "セットアップの操作が不正です。")),
    }
    Ok(0)
}

fn main() -> ExitCode {
    let exe = std::env::current_exe().expect("setup executable path");
    let stage = exe.parent().expect("setup working directory");
    let arguments: Vec<_> = std::env::args_os().skip(1).collect();
    match run(stage, &arguments) {
        Ok(code) => ExitCode::from(code),
        Err(error) => {
            let detail = error.detail.replace(['\r', '\n'], " ");
            let bytes: Vec<_> = std::iter::once(0xfeff)
                .chain(detail.encode_utf16())
                .flat_map(u16::to_le_bytes)
                .collect();
            let _ = fs::write(stage.join(OsStr::new("detail.txt")), bytes);
            ExitCode::from(error.code)
        }
    }
}

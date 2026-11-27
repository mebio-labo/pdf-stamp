#![forbid(unsafe_code)]

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use crate::error::{Error, ErrorCode};
use crate::large_buffer::{self, AllocationError};
use crate::platform_fs::{self, CommitError, FileId};

pub(crate) struct Paths {
    pub(crate) input: PathBuf,
    output: PathBuf,
    output_has_filename: bool,
}

impl Paths {
    pub(crate) fn resolve(input: &Path, output: &Path, base: Option<&Path>) -> Result<Self, Error> {
        let input = platform_fs::absolute_path(input, base).map_err(read_failed)?;
        let output_has_filename = platform_fs::has_file_name(output);
        let output = platform_fs::absolute_path(output, base)
            .map_err(|error| Error::with_detail(ErrorCode::OutputInvalidPath, error.to_string()))?;
        Ok(Self {
            input,
            output,
            output_has_filename,
        })
    }

    pub(crate) fn check_output(&self, overwrite: bool, input: &Input) -> Result<Output<'_>, Error> {
        Output::check(&self.output, self.output_has_filename, overwrite, input)
    }
}

pub(crate) struct Input {
    // Keep the originally opened handle, including the Windows sharing restriction, until commit.
    _file: File,
    id: FileId,
    trusted: bool,
    pub(crate) bytes: Vec<u8>,
}

pub(crate) fn read_input(path: &Path) -> Result<Input, Error> {
    let mut file = platform_fs::open_input(path).map_err(|error| {
        if error.kind() == io::ErrorKind::NotFound {
            Error::with_detail(ErrorCode::InputNotFound, path.to_string_lossy())
        } else {
            read_failed(error)
        }
    })?;
    let metadata = file.metadata().map_err(read_failed)?;
    if !platform_fs::is_regular_input(&file, &metadata) {
        return Err(Error::with_detail(
            ErrorCode::InputReadFailed,
            "通常のファイルではありません。",
        ));
    }
    let id = platform_fs::input_id(&file, &metadata).map_err(|error| {
        identity_failed(format!("入力ファイルの識別情報を取得できません。{error}"))
    })?;
    let trusted = platform_fs::trusted_input(&file);
    let mut bytes = large_buffer::allocate(metadata.len())?;
    file.read_to_end(&mut bytes).map_err(|error| {
        if error.kind() == io::ErrorKind::OutOfMemory {
            AllocationError((bytes.len() as u64).saturating_add(1).max(metadata.len())).into()
        } else {
            read_failed(error)
        }
    })?;
    Ok(Input {
        _file: file,
        id,
        trusted,
        bytes,
    })
}

pub(crate) struct Output<'a> {
    path: &'a Path,
    parent: &'a Path,
    overwrite: bool,
}

impl<'a> Output<'a> {
    fn check(
        path: &'a Path,
        has_filename: bool,
        overwrite: bool,
        input: &Input,
    ) -> Result<Self, Error> {
        let parent = path
            .parent()
            .filter(|_| has_filename && platform_fs::has_file_name(path))
            .ok_or_else(|| {
                Error::with_detail(
                    ErrorCode::OutputInvalidPath,
                    "出力先のファイル名がありません。",
                )
            })?;
        let output = Self {
            path,
            parent,
            overwrite,
        };
        output.confirm(input, false)?;
        #[cfg(test)]
        test_hooks::run(test_hooks::Stage::AfterCheck).map_err(write_failed)?;
        Ok(output)
    }

    pub(crate) fn save(&self, input: &Input, bytes: &[u8]) -> Result<(), Error> {
        let (mut temporary, mut file) = TemporaryFile::create(self.parent)?;
        let written = write_and_sync(&mut file, bytes);
        drop(file);
        written.map_err(write_failed)?;

        self.confirm(input, true)?;
        #[cfg(test)]
        test_hooks::run(test_hooks::Stage::BeforeCommit).map_err(write_failed)?;
        platform_fs::commit(&temporary.path, self.path, self.overwrite).map_err(
            |error| match error {
                CommitError::Exists => self.exists(),
                CommitError::Unsupported(error) => Error::with_detail(
                    ErrorCode::OutputFsUnsupported,
                    format!("排他的な名前変更またはハードリンクを使用できません。{error}"),
                ),
                CommitError::Write(error) => write_failed(error),
            },
        )?;
        temporary.pending = false;
        Ok(())
    }

    fn confirm(&self, input: &Input, before_commit: bool) -> Result<(), Error> {
        let directory = fs::metadata(self.parent).map_err(|error| {
            Error::with_detail(
                ErrorCode::OutputInvalidPath,
                format!("親ディレクトリを確認できません。{error}"),
            )
        })?;
        if !directory.is_dir() {
            return Err(Error::with_detail(
                ErrorCode::OutputInvalidPath,
                "親パスがディレクトリではありません。",
            ));
        }

        let entry = match fs::symlink_metadata(self.path) {
            Ok(entry) => entry,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(error) if error.kind() == io::ErrorKind::InvalidInput => {
                return Err(Error::with_detail(
                    ErrorCode::OutputInvalidPath,
                    error.to_string(),
                ));
            }
            Err(error) => return Err(output_identity_error(error)),
        };
        let is_link = entry.file_type().is_symlink();
        let target = if is_link {
            match fs::metadata(self.path) {
                Ok(metadata) => metadata,
                // Saving replaces the broken link itself.
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
                    ) =>
                {
                    return if self.overwrite {
                        Ok(())
                    } else {
                        Err(self.exists())
                    };
                }
                Err(error) => return Err(output_identity_error(error)),
            }
        } else {
            entry
        };
        if target.is_dir() {
            return Err(Error::with_detail(
                ErrorCode::OutputInvalidPath,
                "出力先がディレクトリです。",
            ));
        }
        if platform_fs::output_id(self.path, &target).map_err(output_identity_error)? == input.id {
            return Err(Error::new(ErrorCode::OutputSameAsInput));
        }
        if !self.overwrite {
            return Err(self.exists());
        }
        if before_commit && !self.trusted_distinction(input, is_link) {
            let same = same_contents(self.path, &input.bytes).map_err(|error| {
                identity_failed(format!("入力と出力先の内容を比較できません。{error}"))
            })?;
            if same {
                return Err(identity_failed(
                    "ファイル識別情報で区別できない場所にあり、入力と出力先の内容が一致します。",
                ));
            }
        }
        Ok(())
    }

    fn trusted_distinction(&self, input: &Input, is_link: bool) -> bool {
        #[cfg(test)]
        if test_hooks::comparison_forced() {
            return false;
        }
        input.trusted && platform_fs::trusted_output(self.parent, self.path, is_link)
    }

    fn exists(&self) -> Error {
        Error::with_detail(ErrorCode::OutputExists, self.path.to_string_lossy())
    }
}

fn same_contents(path: &Path, expected: &[u8]) -> io::Result<bool> {
    let mut file = platform_fs::open_input(path)?;
    let metadata = file.metadata()?;
    if !platform_fs::is_regular_input(&file, &metadata) {
        return Err(io::Error::other("比較先が通常のファイルではありません。"));
    }
    if metadata.len() != expected.len() as u64 {
        return Ok(false);
    }
    let mut buffer = [0; 64 * 1024];
    for chunk in expected.chunks(buffer.len()) {
        let buffer = &mut buffer[..chunk.len()];
        #[cfg(test)]
        test_hooks::run(test_hooks::Stage::CompareRead)?;
        file.read_exact(buffer)?;
        if buffer != chunk {
            return Ok(false);
        }
    }
    Ok(true)
}

struct TemporaryFile {
    path: PathBuf,
    pending: bool,
}

impl TemporaryFile {
    fn create(parent: &Path) -> Result<(Self, File), Error> {
        for _ in 0..100 {
            let mut bytes = [0; 8];
            getrandom::fill(&mut bytes).map_err(|error| {
                Error::with_detail(
                    ErrorCode::OutputWriteFailed,
                    format!("一時ファイル名の乱数を取得できません。{error}"),
                )
            })?;
            let name = format!(".pdf-stamp-{:016x}.tmp", u64::from_ne_bytes(bytes));
            let path = parent.join(name);
            match OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(file) => {
                    return Ok((
                        Self {
                            path,
                            pending: true,
                        },
                        file,
                    ));
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(write_failed(error)),
            }
        }
        Err(Error::with_detail(
            ErrorCode::OutputWriteFailed,
            "一時ファイルの名前が100回衝突しました。",
        ))
    }
}

impl Drop for TemporaryFile {
    fn drop(&mut self) {
        if self.pending {
            let _ = fs::remove_file(&self.path);
        }
    }
}

fn write_and_sync(file: &mut File, bytes: &[u8]) -> io::Result<()> {
    #[cfg(test)]
    let bytes = if let Some(hook) = test_hooks::take(test_hooks::Stage::DuringWrite) {
        let (first, rest) = bytes.split_at(bytes.len() / 2);
        file.write_all(first)?;
        hook()?;
        rest
    } else {
        bytes
    };
    file.write_all(bytes)?;
    file.sync_all()
}

fn read_failed(error: io::Error) -> Error {
    Error::with_detail(ErrorCode::InputReadFailed, error.to_string())
}

fn write_failed(error: io::Error) -> Error {
    Error::with_detail(ErrorCode::OutputWriteFailed, error.to_string())
}

fn identity_failed(detail: impl Into<String>) -> Error {
    Error::with_detail(ErrorCode::OutputIdentityUnverifiable, detail)
}

fn output_identity_error(error: io::Error) -> Error {
    identity_failed(format!("出力先の識別情報を取得できません。{error}"))
}

#[cfg(test)]
pub(crate) mod test_hooks {
    use std::cell::{Cell, RefCell};
    use std::io;

    #[derive(Clone, Copy)]
    pub(crate) enum Stage {
        AfterCheck,
        BeforeCommit,
        DuringWrite,
        CompareRead,
    }

    type Hook = Box<dyn FnOnce() -> io::Result<()>>;
    thread_local! {
        static HOOKS: RefCell<[Option<Hook>; 4]> = const { RefCell::new([None, None, None, None]) };
        static FORCE_COMPARISON: Cell<bool> = const { Cell::new(false) };
    }

    pub(crate) fn install(stage: Stage, hook: impl FnOnce() -> io::Result<()> + 'static) {
        HOOKS.with(|hooks| hooks.borrow_mut()[stage as usize] = Some(Box::new(hook)));
    }

    pub(super) fn take(stage: Stage) -> Option<Hook> {
        HOOKS.with(|hooks| hooks.borrow_mut()[stage as usize].take())
    }

    pub(super) fn run(stage: Stage) -> io::Result<()> {
        take(stage).map_or(Ok(()), |hook| hook())
    }

    pub(crate) fn force_comparison() {
        FORCE_COMPARISON.with(|flag| flag.set(true));
    }

    pub(super) fn comparison_forced() -> bool {
        FORCE_COMPARISON.with(Cell::get)
    }
}

use std::env;
use std::ffi::{CStr, CString};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus};
use std::thread;
use std::time::{Duration, Instant};

use tempfile::{TempDir, tempdir};

use super::{Processed, process_with_font_source};
use crate::error::{Error, ErrorCode, ErrorCode::*};
use crate::file_io::test_hooks::{self, Stage};
use crate::fonts::FontSource;
use crate::pdf_test_support::break_xref;
use crate::platform_fs::{self, test_support};
use crate::qpdf::Document;
use crate::settings::{ProcessRequest, RequestedPosition};
use crate::test_fonts;
use crate::watermark_pdf::blank_pdf;

struct Fixture {
    dir: TempDir,
    input: PathBuf,
    output: PathBuf,
    original: Vec<u8>,
}

impl Fixture {
    fn new() -> Self {
        let dir = tempdir().unwrap();
        let input = dir.path().join("input.pdf");
        let output = dir.path().join("output.pdf");
        let original = blank_pdf(&[(100.0, 150.0)]);
        fs::write(&input, &original).unwrap();
        Self {
            dir,
            input,
            output,
            original,
        }
    }

    fn run(&self, overwrite: bool) -> Result<Processed, Error> {
        process(&self.input, &self.output, overwrite)
    }

    fn assert_failure(&self, code: ErrorCode) {
        assert_eq!(self.run(false).unwrap_err().code(), code);
        assert!(!self.output.exists());
        assert!(temporary_files(self.dir.path()).is_empty());
    }
}

fn process(input: &Path, output: &Path, overwrite: bool) -> Result<Processed, Error> {
    process_with_font(
        input,
        output,
        overwrite,
        "透かし123",
        test_fonts::POSTSCRIPT_NAME,
        test_fonts::DIRECTORY.as_ref(),
    )
}

fn process_with_font(
    input: &Path,
    output: &Path,
    overwrite: bool,
    text: &str,
    font: &str,
    fonts: &Path,
) -> Result<Processed, Error> {
    process_with_font_source(
        request(input, output, overwrite, text, font),
        FontSource::Directory(fonts.into()),
    )
}

fn request(
    input: &Path,
    output: &Path,
    overwrite: bool,
    text: &str,
    font: &str,
) -> ProcessRequest<RequestedPosition> {
    let json = serde_json::json!({
        "input_path": input,
        "output_path": output,
        "overwrite": overwrite,
        "watermark": { "text": text, "font_postscript_name": font },
        "protection": { "owner_password": "fixture owner" }
    });
    ProcessRequest::from_json(&json.to_string()).unwrap()
}

fn temporary_files(directory: &Path) -> Vec<PathBuf> {
    fs::read_dir(directory)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            path.file_name()
                .unwrap()
                .to_str()
                .is_some_and(|name| name.starts_with(".pdf-stamp-") && name.ends_with(".tmp"))
        })
        .collect()
}

#[test]
fn writes_verified_output_with_shared_forms_and_one_embedded_subset() {
    let fixture = Fixture::new();
    let blank = blank_pdf(&[(100.0, 150.0); 3]);
    let doc = Document::read(&blank, c"fixture").unwrap();
    doc.page(2)
        .unwrap()
        .replace(c"/UserUnit", &doc.parse(c"2").unwrap())
        .unwrap();
    let input = doc.write_unencrypted().unwrap();
    fs::write(&fixture.input, &input).unwrap();

    let result = fixture.run(false).unwrap();
    assert_eq!(result.page_count, 3);
    assert!(result.warnings.is_empty());
    assert_eq!(fs::read(&fixture.input).unwrap(), input);
    assert!(temporary_files(fixture.dir.path()).is_empty());
    let output = fs::read(&fixture.output).unwrap();
    let pdf = Document::read(&output, c"output").unwrap();
    assert!(pdf.encrypted().unwrap());
    let encrypt = pdf.trailer().unwrap().key(c"/Encrypt").unwrap();
    assert_eq!(encrypt.key(c"/R").unwrap().integer().unwrap(), Some(6));
    let permissions = pdf.protection_permissions().unwrap();
    assert!(permissions.print_high_res && permissions.extract);
    assert!(
        !permissions.assemble
            && !permissions.annotate
            && !permissions.fill_forms
            && !permissions.modify_other
    );
    assert_eq!(pdf.page_count().unwrap(), 3);
    let mut forms = Vec::new();
    let mut fonts = Vec::new();
    for index in 0..3 {
        let page = pdf.page(index).unwrap();
        let contents = String::from_utf8(page.page_contents().unwrap()).unwrap();
        let name = contents
            .lines()
            .find_map(|line| {
                line.strip_suffix(" Do")
                    .filter(|name| name.starts_with("/PdfStampWm"))
            })
            .unwrap();
        let name = CString::new(name).unwrap();
        let form = page
            .key(c"/Resources")
            .unwrap()
            .key(c"/XObject")
            .unwrap()
            .key(&name)
            .unwrap();
        forms.push(form.indirect_id().unwrap().unwrap());
        let font = form
            .stream_dictionary()
            .unwrap()
            .key(c"/Resources")
            .unwrap()
            .key(c"/Font")
            .unwrap()
            .key(c"/f0")
            .unwrap();
        fonts.push(font.indirect_id().unwrap().unwrap());
    }
    assert_eq!(forms[0], forms[1]);
    assert_ne!(forms[0], forms[2]);
    assert_eq!(fonts, vec![fonts[0]; 3]);
}

#[test]
fn rejects_missing_non_pdf_directory_and_empty_pdf_inputs() {
    let fixture = Fixture::new();
    fs::remove_file(&fixture.input).unwrap();
    fixture.assert_failure(InputNotFound);
    fs::write(&fixture.input, b"not a PDF").unwrap();
    fixture.assert_failure(InputNotPdf);
    let empty = Document::empty().unwrap().write_unencrypted().unwrap();
    fs::write(&fixture.input, empty).unwrap();
    fixture.assert_failure(InputUnsupported);
    fs::remove_file(&fixture.input).unwrap();
    fs::create_dir(&fixture.input).unwrap();
    fixture.assert_failure(InputReadFailed);
}

fn document_with_root_key(input: &[u8], key: &CStr, value: &CStr) -> Vec<u8> {
    let document = Document::read(input, c"fixture").unwrap();
    document
        .root()
        .unwrap()
        .replace(key, &document.parse(value).unwrap())
        .unwrap();
    document.write_unencrypted().unwrap()
}

#[test]
fn rejects_encrypted_signed_xfa_and_bad_rotation_and_accepts_acroform() {
    let fixture = Fixture::new();
    let pdf = Document::read(&fixture.original, c"fixture").unwrap();
    for user in [c"", c"view password"] {
        let mut settings = crate::protect::encryption(c"owner");
        settings.user = user;
        fs::write(&fixture.input, pdf.write_r6(settings).unwrap()).unwrap();
        fixture.assert_failure(InputEncrypted);
    }

    let signed = document_with_root_key(
        &fixture.original,
        c"/Perms",
        c"<< /DocMDP << /Type /Sig >> >>",
    );
    fs::write(&fixture.input, &signed).unwrap();
    fixture.assert_failure(InputSigned);
    fs::write(&fixture.input, break_xref(signed)).unwrap();
    fixture.assert_failure(InputSigned);
    let xfa = document_with_root_key(
        &fixture.original,
        c"/AcroForm",
        c"<< /XFA [(template) (xml)] >>",
    );
    fs::write(&fixture.input, xfa).unwrap();
    fixture.assert_failure(InputUnsupported);

    pdf.page(0)
        .unwrap()
        .replace(c"/Rotate", &pdf.parse(c"13").unwrap())
        .unwrap();
    fs::write(&fixture.input, pdf.write_unencrypted().unwrap()).unwrap();
    fixture.assert_failure(InputUnsupported);

    let acroform = document_with_root_key(
        &fixture.original,
        c"/AcroForm",
        c"<< /Fields [<< /FT /Tx /T (Field) /V (hello) >>] >>",
    );
    fs::write(&fixture.input, acroform).unwrap();
    fixture.run(false).unwrap();
    let output = fs::read(&fixture.output).unwrap();
    let pdf = Document::read(&output, c"output").unwrap();
    assert_eq!(
        pdf.root()
            .unwrap()
            .key(c"/AcroForm")
            .unwrap()
            .key(c"/Fields")
            .unwrap()
            .array_len()
            .unwrap(),
        1
    );
}

#[test]
fn returns_a_qpdf_repair_warning_on_success() {
    let fixture = Fixture::new();
    fs::write(&fixture.input, break_xref(fixture.original.clone())).unwrap();
    let result = fixture.run(false).unwrap();
    assert_eq!(result.warnings.len(), 1);
    let warning = serde_json::to_value(&result.warnings[0]).unwrap();
    assert_eq!(warning["code"], "INPUT_REPAIRED");
    assert!(fixture.output.is_file());
}

#[test]
fn rejects_missing_nonembeddable_fonts_and_missing_glyphs() {
    let fixture = Fixture::new();
    let blocked = fixture.dir.path().join("fonts");
    fs::create_dir(&blocked).unwrap();
    fs::write(
        blocked.join("blocked.ttf"),
        test_fonts::with_permissions(3, 2),
    )
    .unwrap();

    for (text, font, directory, code) in [
        (
            "透かし",
            "DoesNotExist",
            Path::new(test_fonts::DIRECTORY),
            FontNotFound,
        ),
        (
            "透かし",
            test_fonts::POSTSCRIPT_NAME,
            &blocked,
            FontNotEmbeddable,
        ),
        (
            "🙂",
            test_fonts::POSTSCRIPT_NAME,
            Path::new(test_fonts::DIRECTORY),
            FontMissingGlyphs,
        ),
    ] {
        let error = process_with_font(
            &fixture.input,
            &fixture.output,
            false,
            text,
            font,
            directory,
        )
        .unwrap_err();
        assert_eq!(error.code(), code);
        assert!(!fixture.output.exists());
    }
}

#[test]
fn rejects_the_same_file_for_either_overwrite_mode() {
    let fixture = Fixture::new();
    let hardlink = fixture.dir.path().join("hardlink.pdf");
    fs::hard_link(&fixture.input, &hardlink).unwrap();
    for output in [&fixture.input, &hardlink] {
        for overwrite in [false, true] {
            assert_eq!(
                process(&fixture.input, output, overwrite)
                    .unwrap_err()
                    .code(),
                OutputSameAsInput
            );
        }
    }
    assert_eq!(fs::read(&fixture.input).unwrap(), fixture.original);
}

#[test]
fn case_variant_is_detected_on_case_insensitive_filesystems() {
    let fixture = Fixture::new();
    let alias = fixture.dir.path().join("INPUT.PDF");
    if !alias.exists() {
        eprintln!("未検証: 一時ディレクトリのファイルシステムは大文字と小文字を区別します。");
        return;
    }
    assert_eq!(
        process(&fixture.input, &alias, true).unwrap_err().code(),
        OutputSameAsInput
    );
    println!("確認済み: 大文字・小文字だけが異なる入力への上書きを拒否しました。");
}

#[test]
fn validates_destination_and_requires_overwrite_for_existing_files() {
    let fixture = Fixture::new();
    for output in [
        fixture.dir.path().join("subdir/output.pdf"),
        fixture.dir.path().to_owned(),
        fixture.dir.path().join("missing/"),
        fixture.input.join("output.pdf"),
    ] {
        assert_eq!(
            process(&fixture.input, &output, true).unwrap_err().code(),
            OutputInvalidPath
        );
    }

    fs::write(&fixture.output, b"old").unwrap();
    assert_eq!(fixture.run(false).unwrap_err().code(), OutputExists);
    assert_eq!(fs::read(&fixture.output).unwrap(), b"old");
    fixture.run(true).unwrap();
    assert_ne!(fs::read(&fixture.output).unwrap(), b"old");

    let long_name = format!("{}.pdf", "a".repeat(251));
    let long = fixture.dir.path().join(long_name);
    process(&fixture.input, &long, false).unwrap();
    assert!(long.is_file());
    assert!(temporary_files(fixture.dir.path()).is_empty());
}

#[test]
fn symlink_destinations_never_write_through_the_link() {
    if !test_support::MACOS {
        return;
    }
    let fixture = Fixture::new();
    let link = &fixture.output;
    test_support::symlink(&fixture.input, link).unwrap();
    assert_eq!(fixture.run(false).unwrap_err().code(), OutputSameAsInput);
    assert_eq!(fixture.run(true).unwrap_err().code(), OutputSameAsInput);
    fs::remove_file(link).unwrap();
    let missing = fixture.dir.path().join("missing.pdf");
    test_support::symlink(&missing, link).unwrap();
    assert_eq!(fixture.run(false).unwrap_err().code(), OutputExists);
    fixture.run(true).unwrap();
    assert!(!missing.exists());
    assert!(!fs::symlink_metadata(link).unwrap().file_type().is_symlink());

    fs::remove_file(link).unwrap();
    test_support::symlink(fixture.dir.path(), link).unwrap();
    assert_eq!(fixture.run(true).unwrap_err().code(), OutputInvalidPath);

    fs::remove_file(link).unwrap();
    let other = fixture.dir.path().join("other.pdf");
    fs::write(&other, b"unchanged").unwrap();
    test_support::symlink(&other, link).unwrap();
    fixture.run(true).unwrap();
    assert_eq!(fs::read(&other).unwrap(), b"unchanged");
    assert!(!fs::symlink_metadata(link).unwrap().file_type().is_symlink());
}

#[test]
fn moved_input_and_files_created_during_processing_are_detected() {
    if test_support::MACOS {
        let fixture = Fixture::new();
        let (input, output) = (fixture.input.clone(), fixture.output.clone());
        test_hooks::install(Stage::AfterCheck, move || fs::rename(input, output));
        assert_eq!(fixture.run(true).unwrap_err().code(), OutputSameAsInput);
        assert_eq!(fs::read(&fixture.output).unwrap(), fixture.original);
        assert!(temporary_files(fixture.dir.path()).is_empty());
    }

    for stage in [Stage::AfterCheck, Stage::BeforeCommit] {
        let fixture = Fixture::new();
        let published = fixture.output.clone();
        test_hooks::install(stage, move || fs::write(published, b"concurrent"));
        assert_eq!(fixture.run(false).unwrap_err().code(), OutputExists);
        assert_eq!(fs::read(&fixture.output).unwrap(), b"concurrent");
        assert_eq!(fs::read(&fixture.input).unwrap(), fixture.original);
        assert!(temporary_files(fixture.dir.path()).is_empty());
    }
}

#[cfg(windows)]
#[test]
fn windows_input_handle_prevents_rename_and_removal() {
    use windows_sys::Win32::Foundation::ERROR_SHARING_VIOLATION;

    let fixture = Fixture::new();
    let input = fixture.input.clone();
    let output = fixture.output.clone();
    test_hooks::install(Stage::AfterCheck, move || {
        for result in [fs::rename(&input, &output), fs::remove_file(&input)] {
            assert_eq!(
                result.unwrap_err().raw_os_error(),
                Some(ERROR_SHARING_VIOLATION as i32)
            );
        }
        Ok(())
    });
    fixture.run(false).unwrap();
    assert_eq!(fs::read(&fixture.input).unwrap(), fixture.original);
    assert!(fixture.output.is_file());
}

#[cfg(windows)]
#[test]
#[ignore = "requires a Windows test volume that creates 8.3 aliases"]
fn windows_short_alias_cannot_overwrite_input() {
    let fixture = Fixture::new();
    let input = fixture.dir.path().join("Long PDF input filename.pdf");
    fs::rename(&fixture.input, &input).unwrap();
    let alias = platform_fs::short_path_name(&input)
        .unwrap_or_else(|error| panic!("未検証: 8.3 形式の名前を取得できません。{error}"));
    assert!(
        !alias
            .file_name()
            .unwrap()
            .to_string_lossy()
            .eq_ignore_ascii_case(input.file_name().unwrap().to_string_lossy().as_ref()),
        "未検証: 入力ファイルに 8.3 形式の別名がありません。"
    );
    assert_eq!(
        process(&input, &alias, true).unwrap_err().code(),
        OutputSameAsInput
    );
    assert_eq!(fs::read(&input).unwrap(), fixture.original);
}

#[test]
fn compares_existing_contents_when_file_ids_are_inconclusive() {
    let fixture = Fixture::new();
    test_hooks::force_comparison();
    fs::write(&fixture.output, &fixture.original).unwrap();
    assert_eq!(
        fixture.run(true).unwrap_err().code(),
        OutputIdentityUnverifiable
    );
    assert_eq!(fs::read(&fixture.output).unwrap(), fixture.original);

    test_hooks::install(Stage::CompareRead, || {
        Err(io::Error::other("comparison fixture error"))
    });
    let error = fixture.run(true).unwrap_err();
    assert_eq!(error.code(), OutputIdentityUnverifiable);
    assert!(
        serde_json::to_value(error).unwrap()["detail"]
            .as_str()
            .unwrap()
            .contains("comparison fixture error")
    );
    assert_eq!(fs::read(&fixture.output).unwrap(), fixture.original);

    let mut different = fixture.original.clone();
    let last = different.last_mut().unwrap();
    *last ^= 1;
    fs::write(&fixture.output, &different).unwrap();
    fixture.run(true).unwrap();
    assert_ne!(fs::read(&fixture.output).unwrap(), different);
    assert!(temporary_files(fixture.dir.path()).is_empty());
}

#[test]
fn uses_standard_permissions_and_reports_write_failure_for_read_only_parent() {
    if !test_support::MACOS {
        return;
    }
    let fixture = Fixture::new();
    let normal = fixture.dir.path().join("normal.pdf");
    fs::write(&normal, b"permissions baseline").unwrap();
    let mode = test_support::mode(&normal).unwrap();
    let file = fs::File::open(&fixture.input).unwrap();
    assert!(platform_fs::trusted_input(&file));
    assert!(platform_fs::trusted_output(
        fixture.dir.path(),
        &normal,
        false
    ));

    fixture.run(false).unwrap();
    assert_eq!(test_support::mode(&fixture.output).unwrap(), mode);
    test_support::set_mode(&fixture.output, 0o600).unwrap();
    fixture.run(true).unwrap();
    assert_eq!(test_support::mode(&fixture.output).unwrap(), mode);

    let parent = fixture.dir.path().join("read-only");
    fs::create_dir(&parent).unwrap();
    let parent_mode = test_support::mode(&parent).unwrap();
    test_support::set_mode(&parent, 0o555).unwrap();
    let result = process(&fixture.input, &parent.join("output.pdf"), false);
    test_support::set_mode(&parent, parent_mode).unwrap();
    assert_eq!(result.unwrap_err().code(), OutputWriteFailed);
    assert!(fs::read_dir(&parent).unwrap().next().is_none());
}

#[test]
fn allocation_failures_leave_the_existing_output_untouched() {
    let fixture = Fixture::new();
    fs::write(&fixture.output, b"old").unwrap();
    // Input, copied watermark contents, then copied encrypted output.
    for allocation in 0..3 {
        crate::large_buffer::fail_after(allocation);
        let error = fixture.run(true).unwrap_err();
        assert_eq!(error.code(), OutOfMemory);
        assert!(
            serde_json::to_value(error).unwrap()["detail"]
                .as_str()
                .unwrap()
                .contains("バイト")
        );
        assert_eq!(fs::read(&fixture.input).unwrap(), fixture.original);
        assert_eq!(fs::read(&fixture.output).unwrap(), b"old");
        assert!(temporary_files(fixture.dir.path()).is_empty());
    }
}

const CHILD_MODE: &str = "PDFSTAMP_PIPELINE_TEST_MODE";
const CHILD_ROOT: &str = "PDFSTAMP_PIPELINE_TEST_ROOT";

fn start_child(fixture: &Fixture, mode: &str, cwd: &Path) -> Child {
    Command::new(env::current_exe().unwrap())
        .args([
            "--exact",
            "pipeline::tests::child_process",
            "--ignored",
            "--nocapture",
        ])
        .env(CHILD_MODE, mode)
        .env(CHILD_ROOT, fixture.dir.path())
        .env("PDFSTAMP_TEST_FONT_DIR", test_fonts::DIRECTORY)
        .current_dir(cwd)
        .spawn()
        .unwrap()
}

fn wait_for(child: &mut Child) -> ExitStatus {
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        if let Some(status) = child.try_wait().unwrap() {
            return status;
        }
        thread::sleep(Duration::from_millis(10));
    }
    let _ = child.kill();
    let _ = child.wait();
    panic!("child process exceeded 10 seconds");
}

#[test]
fn relative_paths_keep_the_starting_cwd_even_after_it_changes() {
    let fixture = Fixture::new();
    assert!(wait_for(&mut start_child(&fixture, "relative", fixture.dir.path())).success());
    assert!(fixture.dir.path().join("out.pdf").is_file());
    assert!(!fixture.dir.path().join("other/out.pdf").exists());
    assert!(!fixture.output.exists());
}

#[cfg(windows)]
#[test]
fn windows_relative_long_paths_and_drive_relative_validation() {
    let fixture = Fixture::new();
    let cwd = fixture.dir.path().join("sub");
    fs::create_dir(&cwd).unwrap();
    assert!(wait_for(&mut start_child(&fixture, "windows-paths", &cwd)).success());
}

#[cfg(windows)]
fn check_windows_paths(input: &Path, root: &Path) {
    use std::os::windows::ffi::OsStrExt;

    let output = Path::new(r"..\out.pdf");
    process(input, output, false).unwrap();
    assert!(root.join("out.pdf").is_file());
    assert_eq!(
        process(input, output, false).unwrap_err().code(),
        OutputExists
    );

    let mut deep = PathBuf::from("long");
    for index in 0..6 {
        deep.push(format!("{index}-{}", "a".repeat(48)));
    }
    let full = root.join(&deep);
    fs::create_dir_all(&full).unwrap();
    let long_input = full.join("source.pdf");
    let original = fs::read(input).unwrap();
    fs::write(&long_input, &original).unwrap();
    let long_output = Path::new("..").join(&deep).join("destination.pdf");
    assert!(long_input.as_os_str().encode_wide().count() > 260);
    process(&long_input, &long_output, false).unwrap();
    let absolute_output = full.join("destination.pdf");
    assert_eq!(
        fs::read(&absolute_output).unwrap().get(..5),
        Some(b"%PDF-".as_slice())
    );
    fs::write(&absolute_output, b"replace this").unwrap();
    process(&long_input, &long_output, true).unwrap();
    assert_eq!(
        fs::read(&absolute_output).unwrap().get(..5),
        Some(b"%PDF-".as_slice())
    );
    assert_eq!(fs::read(&long_input).unwrap(), original);
    assert!(temporary_files(&full).is_empty());

    let drive_relative = Path::new("C:foo.pdf");
    assert_eq!(
        process(drive_relative, output, true).unwrap_err().code(),
        InvalidSettings
    );
    assert_eq!(
        process(input, drive_relative, true).unwrap_err().code(),
        InvalidSettings
    );
}

#[test]
fn deleted_cwd_only_blocks_relative_paths() {
    if !test_support::MACOS {
        return;
    }
    let fixture = Fixture::new();
    let cwd = fixture.dir.path().join("deleted-cwd");
    fs::create_dir(&cwd).unwrap();
    assert!(wait_for(&mut start_child(&fixture, "deleted-cwd", &cwd)).success());
    assert!(!cwd.exists());
    assert!(fixture.output.is_file());
}

#[test]
fn opening_fifo_without_a_writer_finishes_without_blocking() {
    if !test_support::MACOS {
        return;
    }
    let fixture = Fixture::new();
    test_support::fifo(&fixture.dir.path().join("fifo")).unwrap();
    assert!(wait_for(&mut start_child(&fixture, "fifo", fixture.dir.path())).success());
    assert!(!fixture.output.exists());
}

#[test]
fn killed_during_temporary_write_preserves_input_and_existing_output() {
    let fixture = Fixture::new();
    fs::write(&fixture.output, b"old").unwrap();
    let marker = fixture.dir.path().join("writing");
    let mut child = start_child(&fixture, "interrupted", fixture.dir.path());
    let deadline = Instant::now() + Duration::from_secs(10);
    while !marker.exists() && Instant::now() < deadline {
        assert!(
            child.try_wait().unwrap().is_none(),
            "child exited before writing"
        );
        thread::sleep(Duration::from_millis(10));
    }
    let ready = marker.exists();
    let _ = child.kill();
    assert!(!child.wait().unwrap().success());
    assert!(ready, "child never began writing the temporary file");
    assert_eq!(fs::read(&fixture.input).unwrap(), fixture.original);
    assert_eq!(fs::read(&fixture.output).unwrap(), b"old");
    let files = temporary_files(fixture.dir.path());
    assert_eq!(files.len(), 1);
    assert!(files[0].metadata().unwrap().len() > 0);
}

#[test]
#[ignore = "launched in a child process by the filesystem integration tests"]
fn child_process() {
    let mode = env::var(CHILD_MODE).unwrap();
    let root = PathBuf::from(env::var_os(CHILD_ROOT).unwrap());
    let input = root.join("input.pdf");
    let output = root.join("output.pdf");
    match mode.as_str() {
        "relative" => {
            let same = process(Path::new("input.pdf"), &input, true).unwrap_err();
            assert_eq!(same.code(), OutputSameAsInput);
            let other = root.join("other");
            fs::create_dir(&other).unwrap();
            test_hooks::install(Stage::AfterCheck, move || env::set_current_dir(other));
            let input = Path::new("input.pdf");
            let output = Path::new("out.pdf");
            if cfg!(feature = "test-hooks") {
                super::process(request(
                    input,
                    output,
                    false,
                    "透かし123",
                    test_fonts::POSTSCRIPT_NAME,
                ))
                .unwrap();
            } else {
                process(input, output, false).unwrap();
            }
            assert_eq!(env::current_dir().unwrap().file_name().unwrap(), "other");
        }
        #[cfg(windows)]
        "windows-paths" => check_windows_paths(&input, &root),
        "deleted-cwd" => {
            fs::remove_dir(env::current_dir().unwrap()).unwrap();
            assert!(env::current_dir().is_err());
            process(&input, &output, false).unwrap();
            assert_eq!(
                process(Path::new("input.pdf"), &output, true)
                    .unwrap_err()
                    .code(),
                InputReadFailed
            );
            assert_eq!(
                process(&input, Path::new("out.pdf"), true)
                    .unwrap_err()
                    .code(),
                OutputWriteFailed
            );
        }
        "fifo" => {
            assert_eq!(
                process(&root.join("fifo"), &output, false)
                    .unwrap_err()
                    .code(),
                InputReadFailed
            );
        }
        "interrupted" => {
            test_hooks::install(Stage::DuringWrite, move || {
                fs::write(root.join("writing"), b"ready")?;
                loop {
                    thread::park();
                }
            });
            process(&input, &output, true).unwrap();
            panic!("child unexpectedly returned after the interrupted write");
        }
        _ => panic!("unknown child mode: {mode}"),
    }
}

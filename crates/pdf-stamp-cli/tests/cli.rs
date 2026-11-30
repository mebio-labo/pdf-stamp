#![forbid(unsafe_code)]

use std::fmt::Write;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::{Value, json};
use tempfile::{TempDir, tempdir};

const FONT: &str = "PdfStampTestJP-Regular";
const FONT_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/fixtures/fonts");
const PASSWORD_ENV: &str = "PDF_STAMP_OWNER_PASSWORD";

fn binary() -> &'static Path {
    Path::new(env!("CARGO_BIN_EXE_pdf-stamp"))
}

fn command_at(path: &Path) -> Command {
    let mut command = Command::new(path);
    command
        .env("PDFSTAMP_TEST_FONT_DIR", FONT_DIR)
        .env_remove(PASSWORD_ENV);
    command
}

fn command() -> Command {
    command_at(binary())
}

fn run(command: &mut Command, code: i32) -> Output {
    let output = command.output().unwrap();
    assert_eq!(
        output.status.code(),
        Some(code),
        "{command:?}\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    output
}

fn assert_error(command: &mut Command, status: i32, code: &str) -> String {
    let output = run(command, status);
    assert!(output.stdout.is_empty());
    let error = String::from_utf8(output.stderr).unwrap();
    assert!(error.starts_with(&format!("エラー[{code}]: ")), "{error}");
    error
}

struct Fixture {
    dir: TempDir,
    input: PathBuf,
    output: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let dir = tempdir().unwrap();
        let input = dir.path().join("入力 sample.pdf");
        let output = dir.path().join("出力 sample.pdf");
        fs::write(&input, pdf(false)).unwrap();
        Self { dir, input, output }
    }

    fn apply(&self) -> Command {
        self.apply_with_text(&["--text", "社外秘"])
    }

    fn apply_with_text(&self, text_args: &[&str]) -> Command {
        let mut command = command();
        command
            .arg("apply")
            .arg(&self.input)
            .arg("-o")
            .arg(&self.output)
            .args(["--font", FONT])
            .args(text_args);
        command
    }

    fn assert_applied(&self, command: &mut Command) {
        let result = run(command, 0);
        assert!(result.stdout.is_empty());
        assert!(
            result.stderr.is_empty(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let output = fs::read(&self.output).unwrap();
        assert!(output.starts_with(b"%PDF-"));
        assert!(
            output
                .windows(b"/Encrypt".len())
                .any(|part| part == b"/Encrypt")
        );
    }
}

fn pdf(repaired: bool) -> String {
    let mut pdf = "%PDF-1.7\n".to_owned();
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>",
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 210 297] /Resources << >> >>",
    ];
    let mut offsets = Vec::new();
    for (index, object) in objects.iter().enumerate() {
        offsets.push(pdf.len());
        writeln!(pdf, "{} 0 obj\n{object}\nendobj", index + 1).unwrap();
    }
    let xref = pdf.len();
    pdf.push_str("xref\n0 4\n0000000000 65535 f \n");
    for offset in offsets {
        writeln!(pdf, "{offset:010} 00000 n ").unwrap();
    }
    let xref = if repaired { 0 } else { xref };
    write!(
        pdf,
        "trailer\n<< /Size 4 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n"
    )
    .unwrap();
    pdf
}

#[test]
fn help_and_version_work_without_the_library_and_have_japanese_help() {
    let dir = tempdir().unwrap();
    let executable = dir.path().join(binary().file_name().unwrap());
    fs::copy(binary(), &executable).unwrap();
    let root = run(command_at(&executable).arg("--help"), 0);
    assert!(root.stderr.is_empty());
    let root = String::from_utf8(root.stdout).unwrap();
    for expected in [
        "使い方:",
        "コマンド:",
        "オプション:",
        "apply",
        "fonts",
        "使い方を表示する",
        "バージョンを表示する",
    ] {
        assert!(root.contains(expected), "{root}");
    }
    for english in [
        "Usage:",
        "Options:",
        "Commands:",
        "Print help",
        "Print version",
    ] {
        assert!(!root.contains(english), "{root}");
    }

    let apply = run(command_at(&executable).args(["apply", "--help"]), 0);
    assert!(apply.stderr.is_empty());
    let apply = String::from_utf8(apply.stdout).unwrap();
    for expected in [
        "pdf-stamp apply <INPUT> -o <OUTPUT> --text <TEXT> --font <POSTSCRIPT_NAME>",
        "引数:",
        "入力 PDF のパス（必須）",
        "出力 PDF のパス（必須）",
        "透かし文字列（必須）。1〜200文字",
        "フォントの PostScript 名（必須）",
        "オプション:",
        "--overwrite",
        "省略時は同名の出力があると OUTPUT_EXISTS",
        "--size <SIZE>",
        "1%〜100%（整数）か 1pt〜500pt",
        "省略時は 100%",
        "--color <#RRGGBB>",
        "省略時は黒 (#000000)",
        "--opacity <PERCENT>",
        "1〜100%、整数）。省略時は 3%",
        "--rotation <DEG>",
        "-180〜180度）。反時計回りが正。省略時は 55度",
        "--position <POSITION>",
        "省略時は center",
        "top-left, top-center, top-right",
        "middle-left, center, middle-right",
        "bottom-left, bottom-center, bottom-right",
        "--offset-x <MM>",
        "横方向のオフセット（-500〜500 mm）。右方向が正。省略時は 0 mm",
        "--offset-y <MM>",
        "縦方向のオフセット（-500〜500 mm）。上方向が正。省略時は 0 mm",
        "--owner-password <PASSWORD>",
        "プロセス一覧",
        "--owner-password-file <PATH>",
        "UTF-8 ファイル。末尾の改行を1つ取り除く",
        "権限パスワード（必須）",
        "半角英数字・記号・スペースの1〜127文字",
        "--owner-password と --owner-password-file は同時に指定できません",
        "両方を省略すると環境変数 PDF_STAMP_OWNER_PASSWORD を使います",
        "いずれも指定しなければ PASSWORD_NOT_SPECIFIED",
        "pdf-stamp apply input.pdf -o output.pdf",
    ] {
        assert!(apply.contains(expected), "不足: {expected}\n{apply}");
    }
    assert!(!apply.contains("Options:"), "{apply}");
    assert!(root.contains(apply.trim()), "{root}");
    let short_help = run(command_at(&executable).arg("-h"), 0);
    assert_eq!(String::from_utf8(short_help.stdout).unwrap(), root);

    let fonts = run(command_at(&executable).args(["fonts", "--help"]), 0);
    assert!(fonts.stderr.is_empty());
    let fonts = String::from_utf8(fonts.stdout).unwrap();
    for expected in [
        "pdf-stamp fonts [--all] [--json]",
        "埋め込みできないフォントと、その理由も表示する",
        "全フォントを JSON 形式で出力する。--all の有無にかかわらず",
        "両方を省略すると、埋め込み可能なフォントを表示します",
        "PostScript 名、フルネーム、ファミリー名、ウェイトの順で、タブ区切り",
    ] {
        assert!(fonts.contains(expected), "不足: {expected}\n{fonts}");
    }
    assert!(root.contains(fonts.trim()), "{root}");
    let version = run(command_at(&executable).arg("--version"), 0);
    assert_eq!(
        String::from_utf8(version.stdout).unwrap(),
        format!("pdf-stamp {}\n", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn loads_only_from_the_expected_location_and_reports_load_errors() {
    let dir = tempdir().unwrap();
    let executable = dir.path().join(binary().file_name().unwrap());
    fs::copy(binary(), &executable).unwrap();
    let expected_directory = if cfg!(target_os = "macos") {
        fs::canonicalize(dir.path()).unwrap()
    } else {
        dir.path().to_owned()
    };
    let expected_library = expected_directory.join(libloading::library_filename("pdfstamp"));

    let error = assert_error(command_at(&executable).arg("fonts"), 1, "LIBRARY_NOT_FOUND");
    assert!(
        error.contains(&expected_library.display().to_string()),
        "{error}"
    );
    assert_error(
        command_at(&executable)
            .arg("fonts")
            .current_dir(binary().parent().unwrap()),
        1,
        "LIBRARY_NOT_FOUND",
    );
    assert_error(
        command_at(&executable).args([
            "apply", "in.pdf", "-o", "out.pdf", "--text", "a", "--font", FONT,
        ]),
        2,
        "PASSWORD_NOT_SPECIFIED",
    );
    assert_error(
        command_at(&executable).args(["fonts", "--invalid"]),
        2,
        "INVALID_ARGUMENTS",
    );
    fs::write(expected_library, b"this is not a dynamic library").unwrap();
    assert_error(
        command_at(&executable).arg("fonts"),
        1,
        "LIBRARY_LOAD_FAILED",
    );
}

#[cfg(target_os = "macos")]
#[test]
fn loads_the_bundle_framework_when_launched_through_a_symlink() {
    use std::os::unix::fs::symlink;

    let dir = tempdir().unwrap();
    let contents = dir.path().join("PDF Stamp.app").join("Contents");
    let frameworks = contents.join("Frameworks");
    let macos = contents.join("MacOS");
    fs::create_dir_all(&frameworks).unwrap();
    fs::create_dir_all(&macos).unwrap();
    let executable = macos.join("pdf-stamp");
    fs::copy(binary(), &executable).unwrap();
    let library = libloading::library_filename("pdfstamp");
    fs::copy(
        binary().parent().unwrap().join(&library),
        frameworks.join(&library),
    )
    .unwrap();
    fs::write(macos.join(&library), b"not the library").unwrap();
    let link = dir.path().join("pdf-stamp");
    symlink(&executable, &link).unwrap();
    let response = run(command_at(&link).args(["fonts", "--json"]), 0);
    assert!(response.stderr.is_empty());
    let value: Value = serde_json::from_slice(&response.stdout).unwrap();
    assert_eq!(value["fonts"][0]["postscript_name"], FONT);
}

#[test]
fn applies_absolute_and_relative_sizes_negative_values_and_hyphenated_text() {
    let a = Fixture::new();
    a.assert_applied(a.apply_with_text(&["--text=-DRAFT-"]).args([
        "--owner-password",
        "fixture",
        "--size",
        "80%",
        "--rotation",
        "-30",
        "--offset-x",
        "-0.5",
        "--offset-y",
        "-5",
        "--position",
        "top-left",
        "--color",
        "#304050",
        "--opacity",
        "30",
    ]));
    let b = Fixture::new();
    b.assert_applied(b.apply().args([
        "--owner-password",
        "fixture",
        "--size",
        "48pt",
        "--rotation=-1e-2",
    ]));
    assert_error(
        a.apply_with_text(&["--text", "-DRAFT-"])
            .args(["--owner-password", "fixture"]),
        2,
        "INVALID_ARGUMENTS",
    );
    let bytes = fs::read(&a.output).unwrap();
    let error = assert_error(
        a.apply().args(["--owner-password", "fixture"]),
        1,
        "OUTPUT_EXISTS",
    );
    assert!(
        error.contains("--overwrite を指定してください。"),
        "{error}"
    );
    assert_eq!(fs::read(&a.output).unwrap(), bytes);
    a.assert_applied(
        a.apply()
            .args(["--owner-password", "fixture", "--overwrite"]),
    );
}

#[test]
fn rejects_bad_argument_types_and_sizes_with_clap_details() {
    let fixture = Fixture::new();
    for (flag, value) in [
        ("--size", "48"),
        ("--size", "48px"),
        ("--size", "80.5%"),
        ("--size", "NaNpt"),
        ("--size", "40 pt"),
        ("--opacity", "NaN"),
        ("--opacity", "99999999999999999999"),
        ("--rotation", "inf"),
        ("--offset-x", "NaN"),
        ("--offset-y", "1e400"),
    ] {
        let error = assert_error(fixture.apply().args([flag, value]), 2, "INVALID_ARGUMENTS");
        assert!(error.contains("詳細: error: invalid value"), "{error}");
        assert!(error.contains(flag), "{error}");
    }
    assert_error(command().arg("apply"), 2, "INVALID_ARGUMENTS");
    assert!(!fixture.output.exists());
}

#[test]
fn uses_library_validation_and_labels_invalid_fields_with_cli_options() {
    let fixture = Fixture::new();
    let error = assert_error(
        fixture.apply_with_text(&["--text", "line\nbreak"]).args([
            "--owner-password=",
            "--opacity",
            "300",
            "--size",
            "501pt",
            "--position",
            "left",
        ]),
        2,
        "INVALID_SETTINGS",
    );
    let lines: Vec<_> = error.lines().collect();
    assert_eq!(lines.len(), 6, "{error}");
    for expected in [
        "--text",
        "--opacity",
        "--size",
        "--position",
        "--owner-password",
    ] {
        assert!(
            lines
                .iter()
                .any(|line| line.starts_with(&format!("  {expected}: "))),
            "{error}"
        );
    }
    assert!(!error.contains("詳細:"), "{error}");
    assert_error(
        fixture
            .apply()
            .args(["--owner-password", "fixture", "--position", "top_left"]),
        2,
        "INVALID_SETTINGS",
    );
    assert!(!fixture.output.exists());
}

#[test]
fn uses_owner_password_argument_file_and_environment_in_order() {
    let fixture = Fixture::new();
    let file = fixture.dir.path().join("password.txt");
    fs::write(&file, b"fixture password\r\n").unwrap();
    fixture.assert_applied(
        fixture
            .apply()
            .args(["--owner-password", "-fixture"])
            .env(PASSWORD_ENV, "日本語"),
    );
    fixture.assert_applied(
        fixture
            .apply()
            .arg("--overwrite")
            .arg("--owner-password-file")
            .arg(&file)
            .env(PASSWORD_ENV, "日本語"),
    );
    fixture.assert_applied(
        fixture
            .apply()
            .arg("--overwrite")
            .env(PASSWORD_ENV, "fixture"),
    );

    assert_error(
        fixture
            .apply()
            .args(["--owner-password", "direct", "--owner-password-file"])
            .arg(&file),
        2,
        "INVALID_ARGUMENTS",
    );
    let error = assert_error(
        fixture.apply().arg("--overwrite").env(PASSWORD_ENV, ""),
        2,
        "INVALID_SETTINGS",
    );
    assert!(error.contains("  PDF_STAMP_OWNER_PASSWORD: "), "{error}");
    for contents in [b"".as_slice(), b"fixture\n\n", b"fixture\r"] {
        fs::write(&file, contents).unwrap();
        let error = assert_error(
            fixture
                .apply()
                .args(["--overwrite", "--owner-password-file"])
                .arg(&file),
            2,
            "INVALID_SETTINGS",
        );
        assert!(error.contains("  --owner-password-file: "), "{error}");
    }
    for content in [Some(b"\xff".as_slice()), None] {
        if let Some(content) = content {
            fs::write(&file, content).unwrap();
        } else {
            fs::remove_file(&file).unwrap();
        }
        let error = assert_error(
            fixture.apply().arg("--owner-password-file").arg(&file),
            2,
            "PASSWORD_FILE_READ_FAILED",
        );
        assert!(error.contains("password.txt"), "{error}");
    }
}

#[cfg(unix)]
#[test]
fn rejects_paths_and_owner_password_environment_values_that_are_not_utf8() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    let fixture = Fixture::new();
    let invalid = OsStr::from_bytes(b"invalid_\xff");
    assert_error(
        fixture.apply().env(PASSWORD_ENV, invalid),
        2,
        "INVALID_ARGUMENTS",
    );
    for (input, output) in [
        (fixture.input.as_os_str(), invalid),
        (invalid, fixture.output.as_os_str()),
    ] {
        assert_error(
            command()
                .arg("apply")
                .arg(input)
                .arg("-o")
                .arg(output)
                .args(["--text", "a", "--font", FONT, "--owner-password", "test"]),
            2,
            "INVALID_ARGUMENTS",
        );
    }
}

#[test]
fn prints_repair_warnings_and_non_settings_failures_to_stderr() {
    let fixture = Fixture::new();
    fs::write(&fixture.input, pdf(true)).unwrap();
    let result = run(fixture.apply().env(PASSWORD_ENV, "fixture"), 0);
    assert!(result.stdout.is_empty());
    let warning = String::from_utf8(result.stderr).unwrap();
    assert!(warning.starts_with("警告[INPUT_REPAIRED]: "), "{warning}");
    assert!(warning.contains("\n詳細: "), "{warning}");
    assert!(
        warning.lines().skip(2).all(|line| line.starts_with("  ")),
        "{warning}"
    );
    fs::remove_file(&fixture.input).unwrap();
    assert_error(
        fixture.apply().env(PASSWORD_ENV, "fixture"),
        1,
        "INPUT_NOT_FOUND",
    );
}

#[test]
fn lists_fonts_as_tsv_and_as_the_library_json() {
    let tsv = run(command().arg("fonts"), 0);
    assert!(tsv.stderr.is_empty());
    let tsv = String::from_utf8(tsv.stdout).unwrap();
    let columns: Vec<_> = tsv.trim_end().split('\t').collect();
    assert_eq!(columns.len(), 4);
    assert_eq!(columns[0], FONT);
    assert_eq!(columns[3], "400");

    let plain = run(command().args(["fonts", "--json"]), 0);
    let all = run(command().args(["fonts", "--all", "--json"]), 0);
    assert!(plain.stderr.is_empty());
    assert_eq!(plain.stdout, all.stdout);
    let value: Value = serde_json::from_slice(&plain.stdout).unwrap();
    assert_eq!(value["ok"], true);
    assert_eq!(value["warnings"], json!([]));
    assert_eq!(value["fonts"][0]["postscript_name"], FONT);
    assert_eq!(value["fonts"][0]["full_name"], columns[1]);
    assert_eq!(value["fonts"][0]["family"], columns[2]);
    assert_eq!(value["fonts"][0]["embeddable"], true);
}

#[test]
fn all_and_json_include_unembeddable_fonts_and_the_reason() {
    let dir = tempdir().unwrap();
    let mut blocked = fs::read(Path::new(FONT_DIR).join(format!("{FONT}.ttf"))).unwrap();
    let table_count = u16::from_be_bytes(blocked[4..6].try_into().unwrap()) as usize;
    let table = blocked[12..12 + 16 * table_count]
        .as_chunks::<16>()
        .0
        .iter()
        .find(|entry| &entry[..4] == b"OS/2")
        .unwrap();
    let offset = u32::from_be_bytes(table[8..12].try_into().unwrap()) as usize;
    blocked[offset + 8..offset + 10].copy_from_slice(&2u16.to_be_bytes());
    fs::write(dir.path().join("blocked.ttf"), blocked).unwrap();
    let mut fonts = command();
    fonts.arg("fonts").env("PDFSTAMP_TEST_FONT_DIR", dir.path());
    assert!(run(&mut fonts, 0).stdout.is_empty());
    let text = String::from_utf8(run(fonts.arg("--all"), 0).stdout).unwrap();
    assert!(text.starts_with(FONT));
    assert!(text.ends_with("\tFONT_NOT_EMBEDDABLE\n"), "{text}");
    let as_json = run(fonts.arg("--json"), 0);
    let value: Value = serde_json::from_slice(&as_json.stdout).unwrap();
    assert_eq!(value["fonts"][0]["embeddable"], false);
    assert_eq!(
        value["fonts"][0]["unavailable_reason"],
        "FONT_NOT_EMBEDDABLE"
    );
}

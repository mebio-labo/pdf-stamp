#![forbid(unsafe_code)]

use std::borrow::Cow;
use std::io::{self, Write};
use std::path::PathBuf;

use serde::Deserialize;

use crate::args::Fonts;
use crate::library::Reply;
use crate::password::Source;

#[derive(Debug)]
pub(crate) enum ClientError {
    InvalidArguments(String),
    PasswordNotSpecified,
    PasswordFileReadFailed(String),
    LibraryNotFound(PathBuf),
    LibraryLoadFailed(String),
    LibraryVersionMismatch(String),
    ResultUnavailable(i32),
}

#[derive(Deserialize)]
struct Diagnostic {
    code: String,
    message: String,
    detail: Option<String>,
}

#[derive(Deserialize)]
struct LibraryError {
    #[serde(flatten)]
    diagnostic: Diagnostic,
    #[serde(default)]
    fields: Vec<FieldError>,
}

#[derive(Deserialize)]
struct FieldError {
    key: String,
    reason: String,
}

#[derive(Deserialize)]
struct ProcessResponse {
    #[serde(default)]
    warnings: Vec<Diagnostic>,
}

#[derive(Deserialize)]
struct FailureResponse {
    error: LibraryError,
    #[serde(default)]
    warnings: Vec<Diagnostic>,
}

#[derive(Deserialize)]
struct FontsResponse {
    fonts: Vec<Font>,
    #[serde(default)]
    warnings: Vec<Diagnostic>,
}

#[derive(Deserialize)]
struct Font {
    postscript_name: String,
    full_name: String,
    family: String,
    weight: u16,
    embeddable: bool,
    unavailable_reason: Option<String>,
}

pub(crate) fn apply(reply: Reply, source: Source) -> Result<u8, ClientError> {
    if reply.code != 0 {
        return failure(&reply, Some(source));
    }
    if let Some(response) = reply.json.as_deref().and_then(decode::<ProcessResponse>) {
        warnings(&response.warnings);
    }
    // The C return value confirms the file was committed even if there is no JSON.
    Ok(0)
}

pub(crate) fn fonts(reply: Reply, options: Fonts) -> Result<u8, ClientError> {
    if reply.code != 0 {
        return failure(&reply, None);
    }
    let text = reply
        .json
        .as_deref()
        .ok_or(ClientError::ResultUnavailable(reply.code))?;
    let response: FontsResponse = decode(text).ok_or(ClientError::ResultUnavailable(reply.code))?;
    warnings(&response.warnings);
    if options.json {
        return Ok(write_stdout(text.as_bytes()));
    }
    let stdout = io::stdout();
    let mut writer = stdout.lock();
    Ok(stdout_result(
        write_fonts(&mut writer, &response.fonts, options.all).and_then(|()| writer.flush()),
    ))
}

fn write_fonts(writer: &mut impl Write, fonts: &[Font], all: bool) -> io::Result<()> {
    for font in fonts.iter().filter(|font| all || font.embeddable) {
        write!(
            writer,
            "{}\t{}\t{}\t{}",
            tsv_cell(&font.postscript_name),
            tsv_cell(&font.full_name),
            tsv_cell(&font.family),
            font.weight,
        )?;
        if all {
            write!(
                writer,
                "\t{}",
                font.unavailable_reason.as_deref().unwrap_or_default()
            )?;
        }
        writeln!(writer)?;
    }
    Ok(())
}

fn tsv_cell(text: &str) -> Cow<'_, str> {
    // Font name tables can contain tabs or newlines. Keep them from changing the TSV layout.
    if text.contains(['\t', '\r', '\n']) {
        text.replace(['\t', '\r', '\n'], " ").into()
    } else {
        text.into()
    }
}

fn decode<T: serde::de::DeserializeOwned>(json: &str) -> Option<T> {
    serde_json::from_str(json).ok()
}

fn failure(reply: &Reply, source: Option<Source>) -> Result<u8, ClientError> {
    let response = reply
        .json
        .as_deref()
        .and_then(decode::<FailureResponse>)
        .ok_or(ClientError::ResultUnavailable(reply.code))?;
    let mut stderr = io::stderr().lock();
    let _ = write_warnings(&mut stderr, &response.warnings);
    let error = response.error;
    let _ = write_failure(&mut stderr, &error, source, reply.code == 1);
    Ok(if reply.code == 1 { 2 } else { 1 })
}

fn write_failure(
    writer: &mut impl Write,
    error: &LibraryError,
    source: Option<Source>,
    invalid_settings: bool,
) -> io::Result<()> {
    let info = &error.diagnostic;
    write_diagnostic(
        writer,
        "エラー",
        &info.code,
        &info.message,
        if invalid_settings {
            None
        } else {
            info.detail.as_deref()
        },
    )?;
    if invalid_settings {
        for field in &error.fields {
            writeln!(
                writer,
                "  {}: {}",
                option_for_field(&field.key, source),
                field.reason
            )?;
        }
    }
    if info.code == "OUTPUT_EXISTS" {
        writeln!(writer, "上書きする場合は --overwrite を指定してください。")?;
    }
    Ok(())
}

fn option_for_field(key: &str, source: Option<Source>) -> &str {
    match key {
        "input_path" => "<INPUT>",
        "output_path" => "--output",
        "overwrite" => "--overwrite",
        "watermark.text" => "--text",
        "watermark.font_postscript_name" => "--font",
        "watermark.size" | "watermark.size.percent" | "watermark.size.pt" => "--size",
        "watermark.color" => "--color",
        "watermark.opacity_percent" => "--opacity",
        "watermark.rotation_deg" => "--rotation",
        "watermark.position" => "--position",
        "watermark.offset_x_mm" => "--offset-x",
        "watermark.offset_y_mm" => "--offset-y",
        "protection.owner_password" => match source {
            Some(source) => source.label(),
            None => key,
        },
        _ => key,
    }
}

pub(crate) fn client_error(error: ClientError) -> u8 {
    let (code, message, detail, status) = match error {
        ClientError::InvalidArguments(detail) => (
            "INVALID_ARGUMENTS",
            "コマンドラインの引数または環境変数の指定が正しくありません。".into(),
            Some(detail),
            2,
        ),
        ClientError::PasswordNotSpecified => (
            "PASSWORD_NOT_SPECIFIED",
            "権限パスワードが指定されていません。".into(),
            None,
            2,
        ),
        ClientError::PasswordFileReadFailed(detail) => (
            "PASSWORD_FILE_READ_FAILED",
            "パスワードファイルを読み込めません。".into(),
            Some(detail),
            2,
        ),
        ClientError::LibraryNotFound(path) => (
            "LIBRARY_NOT_FOUND",
            "共通ライブラリが見つかりません。".into(),
            Some(path.display().to_string()),
            1,
        ),
        ClientError::LibraryLoadFailed(detail) => (
            "LIBRARY_LOAD_FAILED",
            "共通ライブラリを読み込めません。".into(),
            Some(detail),
            1,
        ),
        ClientError::LibraryVersionMismatch(detail) => (
            "LIBRARY_VERSION_MISMATCH",
            "共通ライブラリの版が一致しません。".into(),
            Some(detail),
            1,
        ),
        ClientError::ResultUnavailable(number) => (
            "RESULT_UNAVAILABLE",
            format!("処理に失敗しました（エラー番号 {number}）。"),
            None,
            1,
        ),
    };
    let _ = write_diagnostic(
        &mut io::stderr().lock(),
        "エラー",
        code,
        &message,
        detail.as_deref(),
    );
    status
}

fn warnings(items: &[Diagnostic]) {
    let _ = write_warnings(&mut io::stderr().lock(), items);
}

fn write_warnings(writer: &mut impl Write, items: &[Diagnostic]) -> io::Result<()> {
    for item in items {
        write_diagnostic(
            writer,
            "警告",
            &item.code,
            &item.message,
            item.detail.as_deref(),
        )?;
    }
    Ok(())
}

fn write_diagnostic(
    writer: &mut impl Write,
    kind: &str,
    code: &str,
    message: &str,
    detail: Option<&str>,
) -> io::Result<()> {
    writeln!(writer, "{kind}[{code}]: {message}")?;
    if let Some(detail) = detail {
        let mut lines = detail.trim_end().lines();
        if let Some(line) = lines.next() {
            writeln!(writer, "詳細: {line}")?;
        }
        for line in lines {
            writeln!(writer, "  {line}")?;
        }
    }
    Ok(())
}

pub(crate) fn write_stdout(bytes: &[u8]) -> u8 {
    let mut writer = io::stdout().lock();
    stdout_result(writer.write_all(bytes).and_then(|()| writer.flush()))
}

fn stdout_result(result: io::Result<()>) -> u8 {
    match result {
        Ok(()) => 0,
        Err(error) if error.kind() == io::ErrorKind::BrokenPipe => 0,
        Err(error) => {
            let _ = writeln!(io::stderr().lock(), "標準出力に書き込めません。{error}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn absent_json_uses_the_api_status_and_requires_a_font_result() {
        let no_json = |code| Reply { code, json: None };
        assert!(matches!(apply(no_json(0), Source::File), Ok(0)));
        assert!(matches!(
            apply(no_json(12), Source::File),
            Err(ClientError::ResultUnavailable(12))
        ));
        assert!(matches!(
            fonts(
                no_json(0),
                Fonts {
                    all: false,
                    json: true
                }
            ),
            Err(ClientError::ResultUnavailable(0))
        ));
    }

    #[test]
    fn tsv_font_names_cannot_add_rows_or_columns() {
        let font = Font {
            postscript_name: "Fixture-Regular".into(),
            full_name: "Fixture\tRegular".into(),
            family: "Fixture\r\nFamily".into(),
            weight: 400,
            embeddable: true,
            unavailable_reason: None,
        };
        let mut text = Vec::new();
        write_fonts(&mut text, &[font], true).unwrap();
        assert_eq!(
            text,
            b"Fixture-Regular\tFixture Regular\tFixture  Family\t400\t\n"
        );
    }
}

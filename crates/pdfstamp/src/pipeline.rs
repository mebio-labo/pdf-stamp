#![forbid(unsafe_code)]

use std::env;
use std::path::{Path, PathBuf};

use crate::error::{Error, ErrorCode, FieldError, Warning};
use crate::file_io::{self, Paths};
use crate::fonts::{FontCatalog, FontInfo, FontSource};
use crate::settings::{self, Defaults, Limits, ProcessRequest, RequestedPosition};
use crate::{inspect, overlay, platform_fs, protect, text_layout, watermark_pdf};

#[derive(Debug)]
pub(crate) struct Processed {
    pub(crate) page_count: usize,
    pub(crate) warnings: Vec<Warning>,
}

pub(crate) fn process(request: ProcessRequest<RequestedPosition>) -> Result<Processed, Error> {
    process_with_font_source(request, FontSource::configured())
}

fn process_with_font_source(
    request: ProcessRequest<RequestedPosition>,
    font_source: FontSource,
) -> Result<Processed, Error> {
    let request = request.validate()?;
    let input = Path::new(&request.input_path);
    let output = Path::new(&request.output_path);
    let base = starting_directory(input, output)?;
    let paths = Paths::resolve(input, output, base.as_deref())?;

    let fonts = FontCatalog::new(font_source);
    let font = fonts.load(&request.watermark.font_postscript_name)?;
    let layout = text_layout::layout(&font, &request.watermark.text)?;

    let input = file_io::read_input(&paths.input)?;
    let output = paths.check_output(request.overwrite, &input)?;
    let input_name = paths
        .input
        .file_name()
        .unwrap_or(paths.input.as_os_str())
        .to_string_lossy();
    let inspected = inspect::inspect(&input.bytes, &input_name)?;
    let watermark = watermark_pdf::generate(&inspected.pages, &request.watermark, &font, &layout)?;
    let page_count = inspected.pages.len();
    let overlaid = overlay::apply(inspected.document, &inspected.pages, &watermark)?;
    let bytes = protect::write(&overlaid, &request.protection.owner_password, page_count)?;
    let warnings = inspect::repair_warning(&overlaid).into_iter().collect();
    let result = Processed {
        page_count,
        warnings,
    };
    drop(overlaid);

    output.save(&input, &bytes)?;
    Ok(result)
}

pub(crate) fn list_fonts() -> Vec<FontInfo> {
    FontCatalog::new(FontSource::configured()).list()
}

pub(crate) fn defaults() -> (Defaults, Limits) {
    (settings::defaults(), settings::limits())
}

fn starting_directory(input: &Path, output: &Path) -> Result<Option<PathBuf>, Error> {
    for (key, path) in [("input_path", input), ("output_path", output)] {
        if platform_fs::drive_relative(path) {
            return Err(Error::invalid_settings(vec![FieldError {
                key,
                reason: "ドライブ相対パスは指定できません。".into(),
            }]));
        }
    }
    if input.is_absolute() && output.is_absolute() {
        return Ok(None);
    }
    let code = if input.is_absolute() {
        ErrorCode::OutputWriteFailed
    } else {
        ErrorCode::InputReadFailed
    };
    env::current_dir().map(Some).map_err(|error| {
        Error::with_detail(code, format!("作業ディレクトリを取得できません。{error}"))
    })
}

#[cfg(test)]
#[path = "pipeline_tests.rs"]
mod tests;

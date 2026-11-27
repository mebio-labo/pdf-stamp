#[allow(dead_code, reason = "the C API uses the error codes in stage 7")]
mod error;
mod file_io;
mod fonts;
mod geometry;
mod inspect;
mod large_buffer;
mod overlay;
#[cfg(test)]
mod pdf_test_support;
#[allow(dead_code, reason = "the C API calls the pipeline in stage 7")]
mod pipeline;
mod platform_fs;
mod protect;
mod qpdf;
#[allow(
    dead_code,
    reason = "the C API parses JSON and returns defaults in stage 7"
)]
mod settings;
#[cfg(test)]
mod test_fonts;
mod text_layout;
mod watermark_pdf;

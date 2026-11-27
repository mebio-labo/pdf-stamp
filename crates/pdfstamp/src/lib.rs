#[allow(
    dead_code,
    reason = "the error types are used by later processing stages"
)]
mod error;
#[allow(
    dead_code,
    reason = "font lookup and listing are called by the later pipeline"
)]
mod fonts;
#[allow(
    dead_code,
    reason = "page geometry is called by the later PDF inspection"
)]
mod geometry;
#[allow(dead_code, reason = "PDF inspection is called by the stage 6 pipeline")]
mod inspect;
#[allow(dead_code, reason = "PDF overlay is called by the stage 6 pipeline")]
mod overlay;
#[cfg(test)]
mod pdf_test_support;
mod platform_fs;
#[allow(dead_code, reason = "PDF protection is called by the stage 6 pipeline")]
mod protect;
#[allow(
    dead_code,
    reason = "PDF processing is wired into the stage 6 pipeline"
)]
mod qpdf;
#[allow(
    dead_code,
    reason = "the pipeline and C API are implemented in later stages"
)]
mod settings;
#[cfg(test)]
mod test_fonts;
#[allow(dead_code, reason = "text layout is called by the later pipeline")]
mod text_layout;
#[allow(
    dead_code,
    reason = "watermark generation is called by the later pipeline"
)]
mod watermark_pdf;

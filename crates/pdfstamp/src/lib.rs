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
mod platform_fs;
#[allow(
    dead_code,
    reason = "the pipeline and C API are implemented in later stages"
)]
mod settings;
#[cfg(test)]
mod test_fonts;
#[allow(
    dead_code,
    reason = "watermark rendering is implemented in the next stage"
)]
mod text_layout;

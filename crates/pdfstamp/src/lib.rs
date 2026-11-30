mod api;
mod error;
mod file_io;
mod fonts;
mod geometry;
mod inspect;
mod large_buffer;
mod overlay;
#[cfg(test)]
mod pdf_test_support;
mod pipeline;
mod platform_fs;
mod protect;
mod qpdf;
mod settings;
#[path = "../../settings_values.rs"]
mod settings_values;
#[cfg(test)]
mod test_fonts;
mod text_layout;
mod watermark_pdf;

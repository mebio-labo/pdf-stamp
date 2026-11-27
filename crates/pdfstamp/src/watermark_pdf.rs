#![forbid(unsafe_code)]

use std::collections::HashMap;

use krilla::Document;
use krilla::color::rgb;
use krilla::geom::{Point, Transform};
use krilla::num::NormalizedF32;
use krilla::page::PageSettings;
use krilla::paint::Fill;
use krilla::text::{Font, GlyphId, KrillaGlyph};

use crate::error::{Error, ErrorCode};
use crate::fonts::FontData;
use crate::geometry::{DisplayPage, PageGeometry, Position, RotatedInk};
use crate::settings::{WatermarkSettings, WatermarkSize};
use crate::text_layout::TextLayout;

pub(crate) struct WatermarkPdf {
    pub(crate) bytes: Vec<u8>,
    /// Dimensions of each watermark page, in PDF page order.
    pub(crate) pages: Vec<DisplayPage>,
    /// Maps each input page to the corresponding zero-based watermark page index.
    pub(crate) page_map: Vec<usize>,
}

/// Generate watermark pages from validated settings and their shaped text.
pub(crate) fn generate(
    input_pages: &[PageGeometry],
    settings: &WatermarkSettings<Position>,
    data: &FontData,
    layout: &TextLayout,
) -> Result<WatermarkPdf, Error> {
    if input_pages.is_empty() {
        return Err(Error::with_detail(
            ErrorCode::InputUnsupported,
            "ページがありません。",
        ));
    }
    let font = Font::new(data.bytes.clone().into(), data.index).ok_or_else(|| {
        Error::with_detail(
            ErrorCode::FontUnsupported,
            "PDFに埋め込むフォントを読み込めませんでした。",
        )
    })?;
    let em = f32::from(layout.units_per_em);
    let glyphs: Vec<_> = layout
        .glyphs
        .iter()
        .map(|glyph| KrillaGlyph {
            glyph_id: GlyphId::new(glyph.id.into()),
            text_range: glyph.text_range.clone(),
            x_advance: glyph.x_advance as f32 / em,
            y_advance: -(glyph.y_advance as f32) / em,
            x_offset: glyph.x_offset as f32 / em,
            y_offset: -(glyph.y_offset as f32) / em,
            location: None,
        })
        .collect();
    let [red, green, blue] = settings
        .rgb()
        .ok_or_else(|| Error::new(ErrorCode::InternalError))?;
    let fill = Fill {
        paint: rgb::Color::new(red, green, blue).into(),
        opacity: NormalizedF32::new(settings.opacity_percent as f32 / 100.0)
            .ok_or_else(|| Error::new(ErrorCode::InternalError))?,
        rule: Default::default(),
    };
    let ink = &layout.ink;
    let ink = RotatedInk::new(
        [ink.x_min, ink.y_min, ink.x_max, ink.y_max],
        settings.rotation_deg,
    );

    let mut document = Document::new();
    let mut page_indices = HashMap::new();
    let mut pages = Vec::new();
    let mut page_map = Vec::with_capacity(input_pages.len());
    for input in input_pages {
        let display = input.display;
        let key = [display.width, display.height, display.user_unit]
            .map(|value| if value == 0.0 { 0 } else { value.to_bits() });
        let index = *page_indices.entry(key).or_insert_with(|| {
            let index = pages.len();
            pages.push(display);
            index
        });
        page_map.push(index);
    }
    for &display in &pages {
        let page_settings = PageSettings::from_wh(display.width as f32, display.height as f32)
            .ok_or_else(|| {
                Error::with_detail(
                    ErrorCode::PdfProcessingFailed,
                    "透かしPDFのページ寸法を表現できません。",
                )
            })?;
        let font_size = match settings.size {
            WatermarkSize::Percent(percent) => {
                ink.fitting_font_size(display, percent as f64 / 100.0)
            }
            WatermarkSize::Pt(points) => display.points_to_units(points),
        };
        let placement = ink.place(
            display,
            font_size,
            settings.position,
            [settings.offset_x_mm, settings.offset_y_mm],
        );
        let font_size = font_size as f32;
        let matrix = placement.draw_transform.map(|value| value as f32);
        if !font_size.is_finite() || font_size <= 0.0 || !matrix.into_iter().all(f32::is_finite) {
            return Err(Error::with_detail(
                ErrorCode::PdfProcessingFailed,
                "透かしの文字サイズまたは配置座標を表現できません。",
            ));
        }

        let [a, b, c, d, e, f] = matrix;
        let mut page = document.start_page_with(page_settings);
        let mut surface = page.surface();
        surface.set_fill(Some(fill.clone()));
        surface.push_transform(&Transform::from_row(a, b, c, d, e, f));
        surface.draw_glyphs(
            Point::from_xy(0.0, 0.0),
            &glyphs,
            font.clone(),
            &settings.text,
            font_size,
            false,
        );
        surface.pop();
        surface.finish();
        page.finish();
    }
    let bytes = document.finish().map_err(|error| {
        Error::with_detail(
            ErrorCode::PdfProcessingFailed,
            format!("透かしPDFの生成に失敗しました。{error:?}"),
        )
    })?;
    Ok(WatermarkPdf {
        bytes,
        pages,
        page_map,
    })
}

#[cfg(test)]
pub(crate) fn blank_pdf(dimensions: &[(f32, f32)]) -> Vec<u8> {
    let mut document = Document::new();
    for &(width, height) in dimensions {
        document
            .start_page_with(PageSettings::from_wh(width, height).unwrap())
            .finish();
    }
    document.finish().unwrap()
}

#[cfg(test)]
#[path = "watermark_pdf_tests.rs"]
mod tests;

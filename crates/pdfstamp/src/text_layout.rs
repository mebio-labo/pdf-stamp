#![forbid(unsafe_code)]

use std::ops::Range;

use rustybuzz::ttf_parser::{self, GlyphId};
use rustybuzz::{Direction, Face, UnicodeBuffer, shape};

use crate::error::{Error, ErrorCode, FieldError};
use crate::fonts::{FontData, unsupported_glyph};

#[derive(Debug)]
pub(crate) struct Glyph {
    pub(crate) id: u16,
    pub(crate) text_range: Range<usize>,
    pub(crate) x_advance: i32,
    pub(crate) y_advance: i32,
    pub(crate) x_offset: i32,
    pub(crate) y_offset: i32,
}

/// Coordinates relative to the text origin, measured in em with y pointing up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct InkBounds {
    pub(crate) x_min: f64,
    pub(crate) y_min: f64,
    pub(crate) x_max: f64,
    pub(crate) y_max: f64,
}

#[derive(Debug)]
pub(crate) struct TextLayout {
    pub(crate) glyphs: Vec<Glyph>,
    pub(crate) units_per_em: u16,
    pub(crate) ink: InkBounds,
}

pub(crate) fn layout(font: &FontData, text: &str) -> Result<TextLayout, Error> {
    let face = Face::from_slice(font.bytes.as_slice(), font.index).ok_or_else(|| {
        Error::with_detail(
            ErrorCode::FontUnsupported,
            "シェーピング用にフォントを読み込めませんでした。",
        )
    })?;
    let mut buffer = UnicodeBuffer::new();
    buffer.push_str(text);
    buffer.set_direction(Direction::LeftToRight);
    buffer.guess_segment_properties();
    let shaped = shape(&face, &[], buffer);

    // Several glyphs can share a cluster. Its end is the next distinct byte offset.
    let mut boundaries: Vec<_> = shaped
        .glyph_infos()
        .iter()
        .map(|info| info.cluster as usize)
        .collect();
    boundaries.push(text.len());
    boundaries.sort_unstable();
    boundaries.dedup();

    let mut glyphs = Vec::with_capacity(shaped.len());
    let mut missing = Vec::new();
    for (info, position) in shaped.glyph_infos().iter().zip(shaped.glyph_positions()) {
        let start = info.cluster as usize;
        let next = boundaries.partition_point(|&boundary| boundary <= start);
        let Some(&end) = boundaries.get(next) else {
            return Err(Error::new(ErrorCode::InternalError));
        };
        let text_range = start..end;
        let cluster = text
            .get(text_range.clone())
            .ok_or_else(|| Error::new(ErrorCode::InternalError))?;
        let id = u16::try_from(info.glyph_id).map_err(|_| Error::new(ErrorCode::InternalError))?;
        if id == 0 {
            collect_missing_characters(cluster, &face, &mut missing);
        }
        glyphs.push(Glyph {
            id,
            text_range,
            x_advance: position.x_advance,
            y_advance: position.y_advance,
            x_offset: position.x_offset,
            y_offset: position.y_offset,
        });
    }
    if !missing.is_empty() {
        return Err(Error::with_detail(
            ErrorCode::FontMissingGlyphs,
            missing.into_iter().collect::<String>(),
        ));
    }

    let units_per_em = face.as_ref().units_per_em();
    let ink = ink_bounds(&face, &glyphs, units_per_em)?;
    Ok(TextLayout {
        glyphs,
        units_per_em,
        ink,
    })
}

fn collect_missing_characters(cluster: &str, face: &ttf_parser::Face<'_>, missing: &mut Vec<char>) {
    // A missing combining mark can share its cluster with a present base glyph.
    let has_unmapped = cluster
        .chars()
        .any(|character| face.glyph_index(character).is_none());
    for character in cluster.chars() {
        if missing.len() == 10 {
            break;
        }
        if (!has_unmapped || face.glyph_index(character).is_none()) && !missing.contains(&character)
        {
            missing.push(character);
        }
    }
}

fn ink_bounds(
    face: &ttf_parser::Face<'_>,
    glyphs: &[Glyph],
    units_per_em: u16,
) -> Result<InkBounds, Error> {
    let mut pen_x = 0_i64;
    let mut pen_y = 0_i64;
    let mut ink: Option<InkBounds> = None;
    for glyph in glyphs {
        let id = GlyphId(glyph.id);
        if unsupported_glyph(face, id) {
            return Err(Error::with_detail(
                ErrorCode::FontUnsupported,
                "透かし文字列にカラー字形またはビットマップ専用の字形があります。",
            ));
        }
        if let Some(bounds) = face.glyph_bounding_box(id) {
            let x = (pen_x + i64::from(glyph.x_offset)) as f64;
            let y = (pen_y + i64::from(glyph.y_offset)) as f64;
            let glyph_ink = InkBounds {
                x_min: x + f64::from(bounds.x_min),
                y_min: y + f64::from(bounds.y_min),
                x_max: x + f64::from(bounds.x_max),
                y_max: y + f64::from(bounds.y_max),
            };
            ink = Some(ink.map_or(glyph_ink, |ink| InkBounds {
                x_min: ink.x_min.min(glyph_ink.x_min),
                y_min: ink.y_min.min(glyph_ink.y_min),
                x_max: ink.x_max.max(glyph_ink.x_max),
                y_max: ink.y_max.max(glyph_ink.y_max),
            }));
        }
        pen_x += i64::from(glyph.x_advance);
        pen_y += i64::from(glyph.y_advance);
    }
    let Some(ink) = ink.filter(|ink| ink.x_min != ink.x_max || ink.y_min != ink.y_max) else {
        return Err(Error::invalid_settings(vec![FieldError {
            key: "watermark.text",
            reason: "描画できる字形を含む文字列を指定してください。".into(),
        }]));
    };
    let em = f64::from(units_per_em);
    Ok(InkBounds {
        x_min: ink.x_min / em,
        y_min: ink.y_min / em,
        x_max: ink.x_max / em,
        y_max: ink.y_max / em,
    })
}

#[cfg(test)]
mod tests;

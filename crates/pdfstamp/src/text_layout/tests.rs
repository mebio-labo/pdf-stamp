use std::sync::Arc;

use serde_json::to_value;

use super::*;
use crate::test_fonts;

fn assert_near(actual: f64, expected: f64) {
    assert!((actual - expected).abs() < 1e-10, "{actual} != {expected}");
}

#[test]
fn square_ink_is_normalized_with_y_pointing_up() {
    let font = test_fonts::instance();
    let layout = layout(&font, "■").unwrap();
    assert_eq!(layout.units_per_em, 1000);
    assert_eq!(layout.glyphs.len(), 1);
    assert_eq!(layout.glyphs[0].text_range, 0..3);
    assert_eq!(
        layout.ink,
        InkBounds {
            x_min: 0.1,
            y_min: -0.02,
            x_max: 0.9,
            y_max: 0.78
        }
    );
}

#[test]
fn ink_respects_both_pen_axes_and_glyph_offsets() {
    let font = test_fonts::instance();
    let face = ttf_parser::Face::parse(font.bytes.as_slice(), 0).unwrap();
    let square = face.glyph_index('■').unwrap().0;
    let glyphs = [
        Glyph {
            id: square,
            text_range: 0..3,
            x_advance: 1000,
            y_advance: 400,
            x_offset: -100,
            y_offset: 200,
        },
        Glyph {
            id: square,
            text_range: 3..6,
            x_advance: 0,
            y_advance: 0,
            x_offset: 200,
            y_offset: -100,
        },
    ];
    let ink = ink_bounds(&face, &glyphs, face.units_per_em()).unwrap();
    assert_eq!(
        ink,
        InkBounds {
            x_min: 0.0,
            y_min: 0.18,
            x_max: 2.1,
            y_max: 1.08
        }
    );
}

#[test]
fn surrounding_spaces_do_not_add_ink_and_internal_spaces_advance_the_pen() {
    let font = test_fonts::instance();
    let bare = layout(&font, "■■").unwrap().ink;
    let trailing = layout(&font, "■■ ").unwrap().ink;
    let leading = layout(&font, " ■■").unwrap();
    let internal = layout(&font, "■ ■").unwrap();
    let space_advance = f64::from(leading.glyphs[0].x_advance) / f64::from(leading.units_per_em);
    assert!(space_advance > 0.0);
    assert_eq!(bare, trailing);
    assert_near(leading.ink.x_min - bare.x_min, space_advance);
    assert_near(leading.ink.x_max - bare.x_max, space_advance);
    assert_eq!(internal.ink.x_min, bare.x_min);
    assert_near(internal.ink.x_max - bare.x_max, space_advance);
    assert_eq!(
        (leading.ink.y_min, leading.ink.y_max),
        (bare.y_min, bare.y_max)
    );
    assert_eq!(
        (internal.ink.y_min, internal.ink.y_max),
        (bare.y_min, bare.y_max)
    );
}

#[test]
fn empty_ink_is_reported_as_invalid_text() {
    let font = test_fonts::instance();
    for text in ["", " \u{00a0}\u{3000}"] {
        let error = layout(&font, text).unwrap_err();
        assert_eq!(error.code(), ErrorCode::InvalidSettings);
        assert_eq!(
            to_value(error).unwrap()["fields"][0]["key"],
            "watermark.text"
        );
    }
}

#[test]
fn missing_characters_are_deduplicated_and_limited_to_ten() {
    let font = test_fonts::instance();
    let error = layout(&font, "透一一二三四五六七八九十百").unwrap_err();
    assert_eq!(error.code(), ErrorCode::FontMissingGlyphs);
    assert_eq!(to_value(error).unwrap()["detail"], "一二三四五六七八九十");
    let error = layout(&font, "I\u{20dd}").unwrap_err();
    assert_eq!(to_value(error).unwrap()["detail"], "\u{20dd}");
}

#[test]
fn unsupported_variation_selector_keeps_the_base_glyph_and_valid_ranges() {
    let font = test_fonts::instance();
    let face = ttf_parser::Face::parse(font.bytes.as_slice(), 0).unwrap();
    let selector = '\u{e01ef}';
    assert!(face.glyph_variation_index('透', selector).is_none());
    let base = layout(&font, "透").unwrap();
    let text = "透\u{e01ef}I";
    let combined = layout(&font, text).unwrap();
    assert_eq!(combined.glyphs[0].id, base.glyphs[0].id);
    assert_eq!(&text[combined.glyphs[0].text_range.clone()], "透\u{e01ef}");
    assert_eq!(
        &text[combined.glyphs.last().unwrap().text_range.clone()],
        "I"
    );
    assert!(combined.glyphs.iter().all(|glyph| glyph.id != 0));
    assert_eq!(layout(&font, "透\u{e01ef}").unwrap().ink, base.ink);
}

#[test]
fn only_text_that_uses_color_glyphs_is_rejected() {
    let face = ttf_parser::Face::parse(test_fonts::BYTES, 0).unwrap();
    let base = face.glyph_index('B').unwrap().0;
    let layer = face.glyph_index('A').unwrap().0;

    // COLR v0 with one base glyph and a single palette layer.
    let mut colr = vec![0, 0, 0, 1, 0, 0, 0, 14, 0, 0, 0, 20, 0, 1];
    colr.extend(base.to_be_bytes());
    colr.extend([0, 0, 0, 1]);
    colr.extend(layer.to_be_bytes());
    colr.extend([0, 0]);
    let cpal = [0, 0, 0, 1, 0, 1, 0, 1, 0, 0, 0, 14, 0, 0, 0, 0, 255, 255];
    let bytes = test_fonts::with_tables(&[], &[(*b"COLR", &colr), (*b"CPAL", &cpal)]);
    let font = FontData {
        bytes: Arc::new(bytes),
        index: 0,
    };
    assert!(layout(&font, "A").is_ok());
    assert_eq!(
        layout(&font, "AB").unwrap_err().code(),
        ErrorCode::FontUnsupported
    );
}

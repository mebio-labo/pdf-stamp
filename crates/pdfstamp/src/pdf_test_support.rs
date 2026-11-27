#![forbid(unsafe_code)]

use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::Pdf;
use hayro::vello_cpu::{Pixmap, color::palette::css::WHITE};
use hayro::{PixmapSettings, RenderCache, RenderSettings, render};

use crate::geometry::{DisplayPage, Position, RotatedInk};
use crate::settings::{WatermarkSettings, WatermarkSize};
use crate::test_fonts;
use crate::text_layout::TextLayout;

pub(crate) const PIXEL_TOLERANCE: f64 = 2.0;

pub(crate) fn watermark(text: &str) -> WatermarkSettings<Position> {
    WatermarkSettings {
        text: text.into(),
        font_postscript_name: test_fonts::POSTSCRIPT_NAME.into(),
        size: WatermarkSize::Percent(100),
        color: "#2040C0".into(),
        opacity_percent: 100,
        rotation_deg: 0.0,
        position: Position::Center,
        offset_x_mm: 0.0,
        offset_y_mm: 0.0,
    }
}

pub(crate) fn render_page(pdf: &Pdf, index: usize, scale: f32) -> Pixmap {
    let page = &pdf.pages()[index];
    render(
        page,
        &RenderCache::new(),
        &InterpreterSettings::default(),
        &RenderSettings::default(),
        &PixmapSettings {
            x_scale: scale,
            y_scale: scale,
            bg_color: WHITE,
        },
    )
}

pub(crate) fn different_pixels<'a>(
    blank: &'a Pixmap,
    marked: &'a Pixmap,
) -> impl Iterator<Item = (usize, usize)> + 'a {
    assert_eq!(
        (blank.width(), blank.height()),
        (marked.width(), marked.height())
    );
    let width = usize::from(marked.width());
    blank
        .data_as_u8_slice()
        .as_chunks::<4>()
        .0
        .iter()
        .zip(marked.data_as_u8_slice().as_chunks::<4>().0)
        .enumerate()
        .filter(|(_, (before, after))| before != after)
        .map(move |(i, _)| (i % width, i / width))
}

pub(crate) fn diff_bounds(blank: &Pixmap, marked: &Pixmap) -> Option<[f64; 4]> {
    let mut pixels = different_pixels(blank, marked);
    let (x, y) = pixels.next()?;
    let bounds = pixels.fold(
        [x, y, x + 1, y + 1],
        |[left, top, right, bottom], (x, y)| {
            [left.min(x), top.min(y), right.max(x + 1), bottom.max(y + 1)]
        },
    );
    Some(bounds.map(|coordinate| coordinate as f64))
}

fn predicted_bounds(
    display: DisplayPage,
    settings: &WatermarkSettings<Position>,
    text: &TextLayout,
) -> [f64; 4] {
    let ink = &text.ink;
    let ink = RotatedInk::new(
        [ink.x_min, ink.y_min, ink.x_max, ink.y_max],
        settings.rotation_deg,
    );
    let size = match settings.size {
        WatermarkSize::Percent(percent) => ink.fitting_font_size(display, percent as f64 / 100.0),
        WatermarkSize::Pt(pt) => display.points_to_units(pt),
    };
    ink.place(
        display,
        size,
        settings.position,
        [settings.offset_x_mm, settings.offset_y_mm],
    )
    .bounds
}

pub(crate) fn compare_render(
    display: DisplayPage,
    settings: &WatermarkSettings<Position>,
    layout: &TextLayout,
    blank: &Pixmap,
    marked: &Pixmap,
    scale: f32,
) {
    let [left, bottom, right, top] = predicted_bounds(display, settings, layout);
    let predicted = [left, display.height - top, right, display.height - bottom]
        .map(|coordinate| coordinate * f64::from(scale));
    let width = f64::from(blank.width());
    let height = f64::from(blank.height());
    let [left, top, right, bottom] = predicted;
    let actual = diff_bounds(blank, marked);
    let fully_outside = left >= width || right <= 0.0 || top >= height || bottom <= 0.0;
    if fully_outside {
        assert!(actual.is_none(), "{settings:?}: {actual:?}");
        return;
    }
    let [a_left, a_top, a_right, a_bottom] =
        actual.unwrap_or_else(|| panic!("{settings:?}: empty render, expected {predicted:?}"));
    let clipped = [
        left.max(0.0),
        top.max(0.0),
        right.min(width),
        bottom.min(height),
    ];
    let actual = [a_left, a_top, a_right, a_bottom];
    let inside_page =
        left >= -1e-6 && top >= -1e-6 && right <= width + 1e-6 && bottom <= height + 1e-6;
    let match_bounds = inside_page && (settings.text == "■" || settings.rotation_deg % 90.0 == 0.0);
    if match_bounds {
        for (a, e) in actual.into_iter().zip(predicted) {
            assert!(
                (a - e).abs() <= PIXEL_TOLERANCE,
                "{settings:?}: actual {actual:?}, expected {predicted:?}"
            );
        }
        if matches!(settings.size, WatermarkSize::Percent(100))
            && settings.position == Position::Center
            && settings.offset_x_mm == 0.0
            && settings.offset_y_mm == 0.0
        {
            let touches_horizontal =
                a_left <= PIXEL_TOLERANCE && width - a_right <= PIXEL_TOLERANCE;
            let touches_vertical = a_top <= PIXEL_TOLERANCE && height - a_bottom <= PIXEL_TOLERANCE;
            assert!(
                touches_horizontal || touches_vertical,
                "{settings:?}: {actual:?}"
            );
        }
    } else {
        assert!(
            a_left >= clipped[0] - PIXEL_TOLERANCE
                && a_top >= clipped[1] - PIXEL_TOLERANCE
                && a_right <= clipped[2] + PIXEL_TOLERANCE
                && a_bottom <= clipped[3] + PIXEL_TOLERANCE,
            "{settings:?}: actual {actual:?}, clipped bounds {clipped:?}"
        );
    }
}

pub(crate) fn break_xref(mut bytes: Vec<u8>) -> Vec<u8> {
    let marker = b"startxref\n";
    let position = bytes
        .windows(marker.len())
        .rposition(|part| part == marker)
        .unwrap();
    let offset = position + marker.len();
    let end = bytes[offset..]
        .iter()
        .position(|&byte| byte == b'\n')
        .unwrap();
    bytes.splice(offset..offset + end, *b"0");
    bytes
}

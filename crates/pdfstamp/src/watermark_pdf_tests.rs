use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::{Pdf, page::Rotation};
use hayro::vello_cpu::{Pixmap, color::palette::css::WHITE};
use hayro::{PixmapSettings, RenderCache, RenderSettings, render};

use super::generate;
use crate::geometry::{DisplayPage, PageGeometry, Position, RotatedInk};
use crate::settings::{WatermarkSettings, WatermarkSize};
use crate::test_fonts;
use crate::text_layout::{TextLayout, layout};

const PIXEL_TOLERANCE: f64 = 2.0;

fn page(width: f64, height: f64, user_unit: f64) -> PageGeometry {
    PageGeometry::new([0.0, 0.0, width, height], None, None, Some(user_unit)).unwrap()
}

fn watermark(text: &str) -> WatermarkSettings<Position> {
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

fn pixmap(pdf: &Pdf, index: usize, scale: f32) -> Pixmap {
    let page = &pdf.pages()[index];
    assert!(matches!(page.rotation(), Rotation::None));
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

fn blank(display: DisplayPage, scale: f32) -> Pixmap {
    let mut doc = krilla::Document::new();
    doc.start_page_with(
        krilla::page::PageSettings::from_wh(display.width as f32, display.height as f32).unwrap(),
    )
    .finish();
    pixmap(&Pdf::new(doc.finish().unwrap()).unwrap(), 0, scale)
}

fn different_pixels<'a>(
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

fn diff_bounds(blank: &Pixmap, marked: &Pixmap) -> Option<[f64; 4]> {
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

fn compare_render(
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
        if matches!(settings.size, WatermarkSize::Percent(100)) {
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

#[test]
fn centered_full_size_matches_or_stays_inside_the_predicted_bounds() {
    let font = test_fonts::instance();
    let pages = [page(595.0, 842.0, 1.0), page(842.0, 595.0, 1.0)];
    let blanks = pages.map(|page| blank(page.display, 1.0));
    for text in ["■", " 透かし123 "] {
        let mut settings = watermark(text);
        let layout = layout(&font, text).unwrap();
        for angle in [0.0, 90.0, -90.0, 180.0, 55.0, -30.0] {
            settings.rotation_deg = angle;
            let output = generate(&pages, &settings, &font, &layout).unwrap();
            let pdf = Pdf::new(output.bytes).unwrap();
            for (i, page) in pages.iter().enumerate() {
                compare_render(
                    page.display,
                    &settings,
                    &layout,
                    &blanks[i],
                    &pixmap(&pdf, i, 1.0),
                    1.0,
                );
            }
        }
    }
}

#[test]
fn each_anchor_renders_with_signed_rotation_and_offsets_including_edge_clipping() {
    use Position::*;
    let page = page(210.0, 140.0, 1.0);
    let blank = blank(page.display, 2.0);
    let font = test_fonts::instance();
    for text in ["■", "透かし123"] {
        let layout = layout(&font, text).unwrap();
        let mut settings = watermark(text);
        settings.size = WatermarkSize::Percent(50);
        for position in [
            TopLeft,
            TopCenter,
            TopRight,
            MiddleLeft,
            Center,
            MiddleRight,
            BottomLeft,
            BottomCenter,
            BottomRight,
        ] {
            settings.position = position;
            for angle in [0.0, 90.0, 55.0, -30.0] {
                settings.rotation_deg = angle;
                for [x, y] in [[0.0, 0.0], [3.5, -5.0]] {
                    settings.offset_x_mm = x;
                    settings.offset_y_mm = y;
                    let output = generate(&[page], &settings, &font, &layout).unwrap();
                    let pdf = Pdf::new(output.bytes).unwrap();
                    compare_render(
                        page.display,
                        &settings,
                        &layout,
                        &blank,
                        &pixmap(&pdf, 0, 2.0),
                        2.0,
                    );
                }
            }
        }
    }
}

#[test]
fn a_fully_off_page_watermark_leaves_no_changed_pixels() {
    let page = page(210.0, 140.0, 1.0);
    let blank = blank(page.display, 2.0);
    let font = test_fonts::instance();
    let layout = layout(&font, "■").unwrap();
    let mut settings = watermark("■");
    settings.offset_x_mm = 200.0;
    settings.rotation_deg = 55.0;
    let output = generate(&[page], &settings, &font, &layout).unwrap();
    let pdf = Pdf::new(output.bytes).unwrap();
    compare_render(
        page.display,
        &settings,
        &layout,
        &blank,
        &pixmap(&pdf, 0, 2.0),
        2.0,
    );
}

#[test]
fn positive_rotation_places_the_right_end_above_the_left_end() {
    let page = page(210.0, 140.0, 1.0);
    let blank = blank(page.display, 2.0);
    let font = test_fonts::instance();
    let mut settings = watermark("■ I");
    settings.size = WatermarkSize::Pt(96.0);
    let layout = layout(&font, &settings.text).unwrap();
    for angle in [55.0, -55.0] {
        settings.rotation_deg = angle;
        let output = generate(&[page], &settings, &font, &layout).unwrap();
        let marked = pixmap(&Pdf::new(output.bytes).unwrap(), 0, 2.0);
        let midpoint = usize::from(marked.height()) / 2;
        let (above, below) =
            different_pixels(&blank, &marked).fold((0, 0), |(above, below), (_, y)| {
                if y < midpoint {
                    (above + 1, below)
                } else {
                    (above, below + 1)
                }
            });
        // The left-hand square has more ink than the narrow right-hand glyph.
        assert!(above > 0 && below > 0);
        if angle > 0.0 {
            assert!(below > above, "{angle}: {above} above, {below} below");
        } else {
            assert!(above > below, "{angle}: {above} above, {below} below");
        }
    }
}

#[test]
fn reuses_exact_display_dimensions_but_keeps_different_user_units_and_sizes() {
    let first = page(210.0, 140.0, 1.0);
    let rotated = PageGeometry::new([7.0, 9.0, 147.0, 219.0], None, Some(90), None).unwrap();
    let scaled = page(210.0, 140.0, 2.0);
    let near_width = page(210.0_f64.next_up(), 140.0, 1.0);
    let larger = page(420.0, 280.0, 1.0);
    let pages = [first, rotated, scaled, near_width, first, larger];
    let font = test_fonts::instance();
    let layout = layout(&font, "■").unwrap();
    let mut settings = watermark("■");
    settings.position = Position::BottomLeft;
    settings.offset_x_mm = 25.4;
    settings.offset_y_mm = 12.7;
    settings.size = WatermarkSize::Pt(48.0);

    let output = generate(&pages, &settings, &font, &layout).unwrap();
    assert_eq!(output.page_map, [0, 0, 1, 2, 0, 3]);
    assert_eq!(output.pages.len(), 4);
    assert_eq!(output.pages[2].width, near_width.display.width);
    let pdf = Pdf::new(output.bytes).unwrap();
    assert_eq!(pdf.pages().len(), output.pages.len());
    for (index, page) in [(0, first), (1, scaled)] {
        let scale = page.display.user_unit as f32;
        let marked = pixmap(&pdf, index, scale);
        let [left, top, right, bottom] = diff_bounds(&blank(page.display, scale), &marked).unwrap();
        let bottom_in_display = f64::from(marked.height()) - bottom;
        for (actual, expected) in [
            (left, 72.0),
            (bottom_in_display, 36.0),
            (right - left, 48.0 * 0.8),
            (bottom - top, 48.0 * 0.8),
        ] {
            assert!(
                (actual - expected).abs() <= PIXEL_TOLERANCE,
                "{actual}, expected {expected}"
            );
        }
    }

    settings = watermark("■");
    settings.size = WatermarkSize::Percent(50);
    let output = generate(&pages, &settings, &font, &layout).unwrap();
    let pdf = Pdf::new(output.bytes).unwrap();
    for (index, page, expected_width) in [(0, first, 70.0), (3, larger, 140.0)] {
        let marked = pixmap(&pdf, index, 1.0);
        let [left, _, right, _] = diff_bounds(&blank(page.display, 1.0), &marked).unwrap();
        assert!((right - left - expected_width).abs() <= PIXEL_TOLERANCE);
    }
}

#[test]
fn renders_configured_rgb_and_opacity() {
    let page = page(100.0, 100.0, 1.0);
    let font = test_fonts::instance();
    let layout = layout(&font, "■").unwrap();
    let mut settings = watermark("■");
    for (opacity, expected) in [(100, [32, 64, 192, 255]), (50, [144, 160, 224, 255])] {
        settings.opacity_percent = opacity;
        let output = generate(&[page], &settings, &font, &layout).unwrap();
        let marked = pixmap(&Pdf::new(output.bytes).unwrap(), 0, 1.0);
        let center = marked.data_as_u8_slice().as_chunks::<4>().0[50 * 100 + 50];
        for (actual, expected) in center.into_iter().zip(expected) {
            assert!(
                actual.abs_diff(expected) <= 2,
                "opacity {opacity}: {center:?}"
            );
        }
    }
}

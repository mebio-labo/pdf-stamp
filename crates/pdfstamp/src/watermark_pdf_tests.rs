use hayro::hayro_syntax::{Pdf, page::Rotation};
use hayro::vello_cpu::Pixmap;

use super::{blank_pdf, generate};
use crate::geometry::{DisplayPage, PageGeometry, Position};
use crate::pdf_test_support::{
    PIXEL_TOLERANCE, compare_render, diff_bounds, different_pixels, render_page, watermark,
};
use crate::settings::WatermarkSize;
use crate::test_fonts;
use crate::text_layout::layout;

fn page(width: f64, height: f64, user_unit: f64) -> PageGeometry {
    PageGeometry::new([0.0, 0.0, width, height], None, None, Some(user_unit)).unwrap()
}

fn pixmap(pdf: &Pdf, index: usize, scale: f32) -> Pixmap {
    assert!(matches!(pdf.pages()[index].rotation(), Rotation::None));
    render_page(pdf, index, scale)
}

fn blank(display: DisplayPage, scale: f32) -> Pixmap {
    let bytes = blank_pdf(&[(display.width as f32, display.height as f32)]);
    pixmap(&Pdf::new(bytes).unwrap(), 0, scale)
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

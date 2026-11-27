use hayro::hayro_syntax::Pdf;

use super::{apply, pdf_number};
use crate::geometry::Position;
use crate::inspect::inspect;
use crate::pdf_test_support::{
    PIXEL_TOLERANCE, compare_render, diff_bounds, different_pixels, render_page, watermark,
};
use crate::qpdf::{Document, Kind, Object};
use crate::settings::{WatermarkSettings, WatermarkSize};
use crate::test_fonts;
use crate::text_layout::{TextLayout, layout};
use crate::watermark_pdf::{blank_pdf, generate};

fn overlay_bytes(
    input: &[u8],
    settings: &WatermarkSettings<Position>,
    font: &crate::fonts::FontData,
    layout: &TextLayout,
) -> Vec<u8> {
    let inspected = inspect(input, "input.pdf").ok().unwrap();
    let watermark = generate(&inspected.pages, settings, font, layout).unwrap();
    apply(inspected.document, &inspected.pages, &watermark)
        .unwrap()
        .write_unencrypted()
        .unwrap()
}

const DISPLAY: [(u16, u16, u16); 7] = [
    (595, 842, 1),
    (842, 595, 1),
    (200, 140, 1),
    (140, 200, 1),
    (210, 140, 1),
    (210, 140, 2),
    (210, 140, 1),
];

fn mixed_pages() -> Vec<u8> {
    let blank = blank_pdf(&[(100.0, 100.0); DISPLAY.len()]);
    let doc = Document::read(&blank, c"fixture").unwrap();
    let pages = doc.root().unwrap().key(c"/Pages").unwrap();
    pages
        .replace(
            c"/MediaBox",
            &doc.parse(c"[17.25 -6.75 157.25 203.25]").unwrap(),
        )
        .unwrap();
    pages
        .replace(c"/Rotate", &doc.parse(c"90").unwrap())
        .unwrap();

    let cases = [
        (c"[0 0 595 842]", c"0", c"null", c"1"),
        (c"[0 0 595 842]", c"90", c"null", c"1"),
        (c"[17.25 -6.75 217.25 133.25]", c"180", c"null", c"1"),
        (
            c"[-50 -50 300 300]",
            c"270",
            c"[17.25 -6.75 217.25 133.25]",
            c"1",
        ),
        (c"[0 0 210 140]", c"0", c"null", c"1"),
        (c"[0 0 210 140]", c"0", c"null", c"2"),
        (c"null", c"null", c"null", c"1"),
    ];
    for (index, (media, rotate, crop, unit)) in cases.into_iter().enumerate() {
        let page = doc.page(index).unwrap();
        for (name, value) in [
            (c"/MediaBox", media),
            (c"/Rotate", rotate),
            (c"/CropBox", crop),
            (c"/UserUnit", unit),
        ] {
            page.replace(name, &doc.parse(value).unwrap()).unwrap();
        }
        if index % 2 == 0 {
            // Keep some original ink, and leave a changed CTM and color for the wrapper to restore.
            let original = doc
                .stream(b"0.8 0.4 0.2 rg\n-50 -50 300 300 re f\n1 0 0 1 40 60 cm")
                .unwrap();
            page.replace(c"/Contents", &original).unwrap();
        }
    }
    doc.write_unencrypted().unwrap()
}

#[test]
fn composition_matches_rendering_rules_for_the_full_matrix() {
    use Position::*;
    let input = mixed_pages();
    let original = Pdf::new(input.clone()).unwrap();
    let inspected = inspect(&input, "input.pdf").ok().unwrap();
    assert_eq!(inspected.pages.len(), DISPLAY.len());
    let originals = DISPLAY.map(|(_, _, unit)| f32::from(unit));
    let originals = originals
        .into_iter()
        .enumerate()
        .map(|(index, scale)| render_page(&original, index, scale))
        .collect::<Vec<_>>();
    for ((geometry, &(width, height, unit)), before) in
        inspected.pages.iter().zip(&DISPLAY).zip(&originals)
    {
        assert_eq!(geometry.display.width, f64::from(width));
        assert_eq!(geometry.display.height, f64::from(height));
        assert_eq!(geometry.display.user_unit, f64::from(unit));
        assert_eq!(
            (before.width(), before.height()),
            (width * unit, height * unit)
        );
    }

    let font = test_fonts::instance();
    for text in ["■", "透かし123"] {
        let text_layout = layout(&font, text).unwrap();
        let mut settings = watermark(text);
        for size in [
            WatermarkSize::Percent(100),
            WatermarkSize::Percent(50),
            WatermarkSize::Pt(48.0),
        ] {
            settings.size = size;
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
                        let marked =
                            Pdf::new(overlay_bytes(&input, &settings, &font, &text_layout))
                                .unwrap();
                        for (index, geometry) in inspected.pages.iter().enumerate() {
                            let scale = f32::from(DISPLAY[index].2);
                            compare_render(
                                geometry.display,
                                &settings,
                                &text_layout,
                                &originals[index],
                                &render_page(&marked, index, scale),
                                scale,
                            );
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn preserves_signed_rotation_and_allows_a_fully_clipped_watermark_on_rotated_pages() {
    let input = mixed_pages();
    let original = Pdf::new(input.clone()).unwrap();
    let font = test_fonts::instance();
    let text_layout = layout(&font, "■ I").unwrap();
    let mut settings = watermark("■ I");
    settings.size = WatermarkSize::Pt(96.0);
    for angle in [-55.0, 55.0] {
        settings.rotation_deg = angle;
        let output = Pdf::new(overlay_bytes(&input, &settings, &font, &text_layout)).unwrap();
        for (index, &(_, height, unit)) in DISPLAY.iter().enumerate() {
            let original = render_page(&original, index, f32::from(unit));
            let marked = render_page(&output, index, f32::from(unit));
            let (above, below) =
                different_pixels(&original, &marked).fold((0, 0), |(above, below), (_, y)| {
                    if y < usize::from(height * unit / 2) {
                        (above + 1, below)
                    } else {
                        (above, below + 1)
                    }
                });
            assert!(above > 0 && below > 0);
            // The left-hand square carries more ink than the glyph on the right end.
            assert_eq!(
                above > below,
                angle < 0.0,
                "page {index}, angle {angle}: {above} above, {below} below"
            );
        }
    }

    settings.offset_x_mm = 500.0;
    let output = Pdf::new(overlay_bytes(&input, &settings, &font, &text_layout)).unwrap();
    for (index, &(_, _, unit)) in DISPLAY.iter().enumerate() {
        assert!(
            diff_bounds(
                &render_page(&original, index, f32::from(unit)),
                &render_page(&output, index, f32::from(unit))
            )
            .is_none()
        );
    }
}

#[test]
fn absolute_size_and_offsets_match_in_physical_units_and_relative_size_follows_page_size() {
    let input = mixed_pages();
    let original = Pdf::new(input.clone()).unwrap();
    let font = test_fonts::instance();
    let text_layout = layout(&font, "■").unwrap();
    let mut settings = watermark("■");
    settings.size = WatermarkSize::Pt(48.0);
    settings.position = Position::BottomLeft;
    settings.offset_x_mm = 25.4;
    settings.offset_y_mm = 12.7;

    let marked = Pdf::new(overlay_bytes(&input, &settings, &font, &text_layout)).unwrap();
    for index in [4, 5, 6] {
        let (_, height, unit) = DISPLAY[index];
        let original = render_page(&original, index, f32::from(unit));
        let after = render_page(&marked, index, f32::from(unit));
        let [left, top, right, bottom] = diff_bounds(&original, &after).unwrap();
        for (actual, expected) in [
            (left, 72.0),
            (f64::from(height * unit) - bottom, 36.0),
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
    let marked = Pdf::new(overlay_bytes(&input, &settings, &font, &text_layout)).unwrap();
    for (index, expected) in [(0, 297.5), (4, 70.0)] {
        let before = render_page(&original, index, 1.0);
        let after = render_page(&marked, index, 1.0);
        let [left, _, right, _] = diff_bounds(&before, &after).unwrap();
        assert!((right - left - expected).abs() <= PIXEL_TOLERANCE);
    }
}

#[test]
fn shares_forms_and_font_and_preserves_original_contents_and_resource_names() {
    let source = blank_pdf(&[(100.0, 100.0); 3]);
    let input = Document::read(&source, c"fixture").unwrap();
    let resources = input.dictionary().unwrap().make_indirect().unwrap();
    let existing = input.stream(b"").unwrap();
    let original_stream = input.stream(b"1 0 0 rg\n0 0 100 100 re f").unwrap();
    let transform = input.stream(b"\n1 0 0 1 50 50 cm").unwrap();
    let xobjects = input.dictionary().unwrap();
    xobjects.replace(c"/PdfStampWm0", &existing).unwrap();
    resources.replace(c"/XObject", &xobjects).unwrap();
    let array = input.array().unwrap();
    array.append(&original_stream).unwrap();
    array.append(&transform).unwrap();
    for index in 0..3 {
        let page = input.page(index).unwrap();
        page.replace(c"/Resources", &resources).unwrap();
        let contents = match index {
            0 => &original_stream,
            1 => &array,
            _ => &input.parse(c"null").unwrap(),
        };
        page.replace(c"/Contents", contents).unwrap();
        if index == 2 {
            page.replace(c"/UserUnit", &input.parse(c"2").unwrap())
                .unwrap();
        }
    }
    let fixture = input.write_unencrypted().unwrap();

    let inspected = inspect(&fixture, "input.pdf").ok().unwrap();
    let xobjects_before = inspected
        .document
        .page(0)
        .unwrap()
        .key(c"/Resources")
        .unwrap()
        .key(c"/XObject")
        .unwrap();
    let existing_id = xobjects_before
        .key(c"/PdfStampWm0")
        .unwrap()
        .indirect_id()
        .unwrap()
        .unwrap();
    let original_stream_id = inspected
        .document
        .page(0)
        .unwrap()
        .key(c"/Contents")
        .unwrap()
        .indirect_id()
        .unwrap()
        .unwrap();
    let transform_id = inspected
        .document
        .page(1)
        .unwrap()
        .key(c"/Contents")
        .unwrap()
        .item(1)
        .unwrap()
        .indirect_id()
        .unwrap()
        .unwrap();
    drop(xobjects_before);

    let font = test_fonts::instance();
    let mut settings = watermark("■");
    settings.size = WatermarkSize::Percent(50);
    let shape = layout(&font, &settings.text).unwrap();
    let watermark = generate(&inspected.pages, &settings, &font, &shape).unwrap();
    let marked = apply(inspected.document, &inspected.pages, &watermark).unwrap();

    fn id(object: Object<'_>) -> (i32, i32) {
        object.indirect_id().unwrap().unwrap()
    }
    fn subset_font(form: &Object<'_>) -> (i32, i32) {
        // krilla names the first font resource f0.
        id(form
            .stream_dictionary()
            .unwrap()
            .key(c"/Resources")
            .unwrap()
            .key(c"/Font")
            .unwrap()
            .key(c"/f0")
            .unwrap())
    }

    let page_zero = marked.page(0).unwrap();
    let page_one = marked.page(1).unwrap();
    let page_two = marked.page(2).unwrap();
    let xobjects = page_zero
        .key(c"/Resources")
        .unwrap()
        .key(c"/XObject")
        .unwrap();
    assert_eq!(id(xobjects.key(c"/PdfStampWm0").unwrap()), existing_id);
    let form = xobjects.key(c"/PdfStampWm1").unwrap();
    assert_eq!(
        id(xobjects.key(c"/PdfStampWm2").unwrap()),
        id(xobjects.key(c"/PdfStampWm1").unwrap())
    );
    let other = xobjects.key(c"/PdfStampWm3").unwrap();
    assert_ne!(form.indirect_id().unwrap(), other.indirect_id().unwrap());
    assert_eq!(subset_font(&form), subset_font(&other));

    for (page, count, name) in [
        (&page_zero, 3, "/PdfStampWm1"),
        (&page_one, 4, "/PdfStampWm2"),
        (&page_two, 2, "/PdfStampWm3"),
    ] {
        let contents = page.key(c"/Contents").unwrap();
        assert!(contents.kind().unwrap() == Kind::Array);
        assert_eq!(contents.array_len().unwrap(), count);
        assert_eq!(
            id(contents.item(0).unwrap()),
            id(page_zero.key(c"/Contents").unwrap().item(0).unwrap())
        );
        let data = String::from_utf8(page.page_contents().unwrap()).unwrap();
        assert!(data.starts_with("q\n"));
        assert!(data.contains(&format!("\nQ\nq\n/Artifact <</Type /Pagination /Subtype /Watermark>> BDC\n1 0 0 1 0 0 cm\n{name} Do\nEMC\nQ\n")), "{data}");
    }
    assert_eq!(
        id(page_zero.key(c"/Contents").unwrap().item(1).unwrap()),
        original_stream_id
    );
    let contents_one = page_one.key(c"/Contents").unwrap();
    assert_eq!(id(contents_one.item(1).unwrap()), original_stream_id);
    assert_eq!(id(contents_one.item(2).unwrap()), transform_id);

    let pdf = Pdf::new(marked.write_unencrypted().unwrap()).unwrap();
    let pixels = render_page(&pdf, 1, 1.0);
    let pixels = pixels.data_as_u8_slice().as_chunks::<4>().0;
    assert_eq!(pixels[0], [255, 0, 0, 255]);
    assert_eq!(pixels[5050], [32, 64, 192, 255]);
}

#[test]
fn pdf_numbers_are_fixed_point_with_at_most_six_decimal_places() {
    for (value, expected) in [
        (1.2345678, "1.234568"),
        (10.125, "10.125"),
        (-2000.0, "-2000"),
        (-0.0, "0"),
        (-1e-12, "0"),
        (1e-12, "0"),
    ] {
        assert_eq!(pdf_number(value), expected);
    }
    let large = pdf_number(1e100);
    assert!(large.bytes().all(|byte| byte.is_ascii_digit()));
    assert_eq!(large.parse::<f64>().unwrap(), 1e100);
}

#[test]
fn encrypted_output_keeps_the_watermark_and_original_page_content() {
    let input = mixed_pages();
    let inspected = inspect(&input, "input.pdf").ok().unwrap();
    let font = test_fonts::instance();
    let mut settings = watermark("透かし123");
    settings.size = WatermarkSize::Percent(50);
    settings.rotation_deg = 55.0;
    let layout = layout(&font, &settings.text).unwrap();
    let watermark = generate(&inspected.pages, &settings, &font, &layout).unwrap();
    let overlaid = apply(inspected.document, &inspected.pages, &watermark).unwrap();
    let protected = crate::protect::write(&overlaid, "test owner", DISPLAY.len()).unwrap();
    let reopened = Document::read(&protected, c"encrypted output").unwrap();
    assert!(reopened.encrypted().unwrap());
    assert_eq!(reopened.page_count().unwrap(), DISPLAY.len());
    let page = reopened.page(0).unwrap();
    let content = String::from_utf8(page.page_contents().unwrap()).unwrap();
    assert!(content.contains("-50 -50 300 300 re f"));
    assert!(content.contains("/Artifact <</Type /Pagination /Subtype /Watermark>> BDC"));
    let resources = page.key(c"/Resources").unwrap().key(c"/XObject").unwrap();
    let form = resources.key(c"/PdfStampWm0").unwrap();
    let form = form.stream_dictionary().unwrap();
    assert!(form.key(c"/Subtype").unwrap().is_name(c"/Form").unwrap());
    let font = form
        .key(c"/Resources")
        .unwrap()
        .key(c"/Font")
        .unwrap()
        .key(c"/f0")
        .unwrap();
    assert!(font.key(c"/ToUnicode").unwrap().kind().unwrap() == Kind::Stream);
}

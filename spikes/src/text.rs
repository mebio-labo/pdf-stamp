use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;
use std::time::Instant;

use fontdb::{Database, Source};
use krilla::Document;
use krilla::color::rgb;
use krilla::geom::Point;
use krilla::num::NormalizedF32;
use krilla::page::PageSettings;
use krilla::paint::Fill;
use krilla::text::{Font, GlyphId, KrillaGlyph};
use rustybuzz::ttf_parser::{Face, Tag};
use rustybuzz::{Direction, UnicodeBuffer};

fn shaped(face: &rustybuzz::Face<'_>, text: &str) -> rustybuzz::GlyphBuffer {
    let mut buffer = UnicodeBuffer::new();
    buffer.push_str(text);
    buffer.guess_segment_properties();
    buffer.set_direction(Direction::LeftToRight);
    rustybuzz::shape(face, &[], buffer)
}

fn render(data: &[u8], index: u32, text: &str) -> Result<Vec<u8>, String> {
    let face = rustybuzz::Face::from_slice(data, index).ok_or("rustybuzz font")?;
    let shaped = shaped(&face, text);
    let infos = shaped.glyph_infos();
    let mut clusters = infos
        .iter()
        .map(|info| info.cluster as usize)
        .collect::<BTreeSet<_>>();
    clusters.insert(text.len());
    let em = face.units_per_em() as f32;
    let glyphs: Vec<_> = infos
        .iter()
        .zip(shaped.glyph_positions())
        .map(|(info, position)| {
            let start = info.cluster as usize;
            let end = *clusters
                .range((std::ops::Bound::Excluded(start), std::ops::Bound::Unbounded))
                .next()
                .unwrap();
            KrillaGlyph {
                glyph_id: GlyphId::new(info.glyph_id),
                text_range: start..end,
                x_advance: position.x_advance as f32 / em,
                x_offset: position.x_offset as f32 / em,
                y_offset: -position.y_offset as f32 / em,
                y_advance: -position.y_advance as f32 / em,
                location: None,
            }
        })
        .collect();

    let font = Font::new(data.to_vec().into(), index).ok_or("krilla font")?;
    let mut document = Document::new();
    let mut page = document.start_page_with(PageSettings::from_wh(360.0, 240.0).unwrap());
    let mut surface = page.surface();
    surface.set_fill(Some(Fill {
        paint: rgb::Color::new(176, 25, 56).into(),
        opacity: NormalizedF32::ONE,
        rule: Default::default(),
    }));
    surface.draw_glyphs(
        Point::from_xy(26.0, 120.0),
        &glyphs,
        font,
        text,
        30.0,
        false,
    );
    surface.finish();
    page.finish();
    document.finish().map_err(|error| format!("{error:?}"))
}

pub fn check_mixed(path: &Path) -> Vec<u8> {
    let data = fs::read(path).unwrap();
    let face = Face::parse(&data, 0).unwrap();
    let ordinary = face.glyph_index('A').unwrap();
    let colored = face.glyph_index('B').unwrap();
    assert!(face.glyph_bounding_box(ordinary).is_some());
    assert!(!face.is_color_glyph(ordinary));
    assert!(face.is_color_glyph(colored));
    render(&data, 0, "AB").unwrap()
}

fn os2(face: &Face<'_>) -> Option<(u16, u16)> {
    let table = face.raw_face().table(Tag::from_bytes(b"OS/2"))?;
    Some((
        u16::from_be_bytes(table.get(..2)?.try_into().ok()?),
        u16::from_be_bytes(table.get(8..10)?.try_into().ok()?),
    ))
}

fn permits_sample(version: u16, flags: u16) -> bool {
    let permissions = flags & 0x000e;
    flags & 1 == 0
        && (version < 3 || permissions.count_ones() <= 1)
        && (version < 2 || flags & 0x0300 == 0)
        && permissions != 2
}

pub fn check_fonts(output: &Path) -> Vec<u8> {
    let start = Instant::now();
    let mut database = Database::new();
    database.load_system_fonts();
    let listed = start.elapsed();
    let mut examples = BTreeMap::new();
    let mut japanese = None;
    let mut parsed = 0;
    for info in database.faces() {
        database.with_face_data(info.id, |data, index| {
            let Ok(face) = Face::parse(data, index) else { return; };
            parsed += 1;
            let tables = face.tables();
            let format = match (tables.glyf.is_some(), tables.cff.is_some()) {
                (true, _) => "glyf",
                (_, true) => "cff",
                _ => "no-outlines",
            };
            let collection = if data.starts_with(b"ttcf") { "collection" } else { "single" };
            let system = matches!(&info.source, Source::File(path) if path.starts_with("/System/Library"));
            let japanese_text = "透かし123";
            let has_japanese = japanese_text.chars().all(|character| face.glyph_index(character).is_some());
            let permissions = os2(&face);
            let allowed = permissions.is_some_and(|(version, flags)| permits_sample(version, flags));
            let can_draw_ascii = "Sample123".chars().all(|character| face.glyph_index(character).is_some());
            let has_color = tables.colr.is_some() || tables.svg.is_some() || tables.sbix.is_some()
                || tables.cbdt.is_some();
            if system && (has_japanese || has_color) {
                println!("font {} {format}/{collection} variable={} color={has_color} OS/2={permissions:?}", info.post_script_name, face.is_variable());
            }
            if !system || !allowed {
                return;
            }
            let test_text = if has_japanese { japanese_text } else { "Sample123" };
            if has_japanese && !face.is_variable() && format != "no-outlines"
                && japanese.is_none() {
                japanese = Some((info.post_script_name.clone(), data.to_vec(), index));
            }
            let label = if face.is_variable() { "variable".to_owned() } else { format!("{format}-{collection}") };
            if can_draw_ascii {
                examples.entry(label).or_insert_with(|| (info.post_script_name.clone(), data.to_vec(), index, test_text.to_owned()));
            }
            if has_color {
                let color_text = ['😀', '❤', '☀', '☺'].into_iter().find(|&character| {
                    face.glyph_index(character).is_some_and(|glyph| face.is_color_glyph(glyph) || face.glyph_raster_image(glyph, u16::MAX).is_some() || face.glyph_svg_image(glyph).is_some())
                });
                if let Some(character) = color_text {
                    let ordinary = face.glyph_index('A').is_some_and(|glyph| face.glyph_bounding_box(glyph).is_some());
                    let (label, text) = if ordinary { ("mixed-color", format!("A{character}")) } else { ("color-only", character.to_string()) };
                    examples.entry(label.to_owned()).or_insert_with(|| (info.post_script_name.clone(), data.to_vec(), index, text));
                }
            }
        });
    }
    println!(
        "fontdb {} faces, {parsed} parsed: load={listed:?}, load+scan={:?}",
        database.len(),
        start.elapsed()
    );
    for (label, (name, data, index, text)) in examples {
        match render(&data, index, &text) {
            Ok(pdf) => {
                fs::write(output.join(format!("font-{label}.pdf")), pdf).unwrap();
                println!("{label}: {name}, krilla wrote PDF");
            }
            Err(error) => println!("{label}: {name}, {error}"),
        }
    }

    let (name, data, index) = japanese.expect("system font with embeddable Japanese glyphs");
    let face = rustybuzz::Face::from_slice(&data, index).unwrap();
    let base = '透';
    let selector = '\u{e01ef}';
    assert!(face.glyph_variation_index(base, selector).is_none());
    let text = format!("{base}{selector}");
    let shaped = shaped(&face, &text);
    assert!(shaped.glyph_infos().iter().all(|glyph| glyph.glyph_id != 0));
    println!(
        "{name}: unsupported VS256 glyphs {:?}",
        shaped
            .glyph_infos()
            .iter()
            .map(|glyph| glyph.glyph_id)
            .collect::<Vec<_>>()
    );
    render(&data, index, "透かし123").unwrap()
}

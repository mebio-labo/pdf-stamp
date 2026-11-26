use std::fs;
use std::path::PathBuf;

use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::Pdf;
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::{PixmapSettings, RenderCache, RenderSettings, render};

#[cfg(target_os = "macos")]
mod filesystem;
mod pdf;
mod text;

fn draw(bytes: Vec<u8>, output: &std::path::Path, label: &str, scaled: bool) {
    let pdf = Pdf::new(bytes).unwrap();
    let cache = RenderCache::new();
    for (index, page) in pdf.pages().iter().enumerate() {
        let scale = if scaled && index == 3 { 2.0 } else { 1.0 };
        let pixmap = render(
            page,
            &cache,
            &InterpreterSettings::default(),
            &RenderSettings::default(),
            &PixmapSettings {
                x_scale: scale,
                y_scale: scale,
                bg_color: WHITE,
            },
        );
        let width = usize::from(pixmap.width());
        let red_pixels = pixmap
            .data_as_u8_slice()
            .as_chunks::<4>()
            .0
            .iter()
            .enumerate()
            .filter(|(_, pixel)| pixel[0] > 200 && pixel[1] < 50 && pixel[2] < 50)
            .map(|(position, _)| (position % width, position / width));
        let bounds = red_pixels.fold(None::<(usize, usize, usize, usize)>, |bounds, (x, y)| {
            Some(match bounds {
                None => (x, y, x, y),
                Some((left, top, right, bottom)) => {
                    (left.min(x), top.min(y), right.max(x), bottom.max(y))
                }
            })
        });
        println!(
            "{label} page {}: {}x{}, red={bounds:?}",
            index + 1,
            pixmap.width(),
            pixmap.height()
        );
        if label == "geometry" || label == "geometry-scaled" {
            let expected = [
                (160, 100, (25, 72, 34, 79)),
                (100, 50, (5, 37, 14, 44)),
                (50, 100, (5, 5, 12, 14)),
                (100, 50, (5, 37, 14, 44)),
            ];
            let expected = if scaled && index == 3 {
                (200, 100, (10, 74, 29, 89))
            } else {
                expected[index]
            };
            assert_eq!(
                (pixmap.width(), pixmap.height(), bounds),
                (expected.0, expected.1, Some(expected.2))
            );
        }
        fs::write(
            output.join(format!("{label}-{}.png", index + 1)),
            pixmap.into_png().unwrap(),
        )
        .unwrap();
    }
}

fn main() {
    let mut arguments = std::env::args_os().skip(1);
    let first = arguments.next().expect("fixture directory or --filesystem");
    #[cfg(target_os = "macos")]
    if first == "--filesystem" {
        let directory = PathBuf::from(arguments.next().expect("empty filesystem test directory"));
        filesystem::check(&directory).unwrap();
        return;
    }
    let output = PathBuf::from(first);
    let input = fs::read(output.join("input.pdf")).unwrap();
    for (name, copy) in [("copy", true), ("no-copy", false)] {
        fs::write(
            output.join(format!("r6-{name}.pdf")),
            pdf::encrypt(&input, copy),
        )
        .unwrap();
    }
    if let Some(path) = arguments.next() {
        pdf::check_certificate(&fs::read(path).unwrap());
    }
    if let Some(path) = arguments.next() {
        let mixed = text::check_mixed(std::path::Path::new(&path));
        fs::write(output.join("font-mixed-color.pdf"), &mixed).unwrap();
        draw(mixed, &output, "font-mixed-color", false);
    }
    let geometry = fs::read(output.join("geometry.pdf")).unwrap();
    draw(geometry.clone(), &output, "geometry", false);
    draw(geometry, &output, "geometry-scaled", true);
    let watermark = text::check_fonts(&output);
    fs::write(output.join("watermark.pdf"), &watermark).unwrap();
    let overlay = pdf::overlay(&input, &watermark);
    fs::write(output.join("overlay.pdf"), &overlay).unwrap();
    draw(overlay, &output, "overlay", false);
}

use std::process::Command;

use rustybuzz::ttf_parser::Tag;
use serde_json::json;
use tempfile::tempdir;

use super::*;
use crate::test_fonts::{self, BYTES, DIRECTORY, POSTSCRIPT_NAME};

#[test]
fn lists_and_loads_the_fixture_by_exact_postscript_name() {
    let catalog = FontCatalog::new(FontSource::Directory(PathBuf::from(DIRECTORY)));
    let fonts = catalog.list();
    assert_eq!(fonts.len(), 1);
    let mut info = serde_json::to_value(&fonts[0]).unwrap();
    let path = PathBuf::from(
        info.as_object_mut()
            .unwrap()
            .remove("path")
            .unwrap()
            .as_str()
            .unwrap(),
    );
    assert_eq!(fs::read(path).unwrap(), BYTES);
    assert_eq!(
        info,
        json!({
            "postscript_name": POSTSCRIPT_NAME, "family": "PDF Stamp テスト",
            "family_en": "PDF Stamp Test JP", "full_name": "PDF Stamp テスト 標準",
            "weight": 400, "italic": false, "index": 0, "embeddable": true, "unavailable_reason": null
        })
    );
    let font = catalog.load(POSTSCRIPT_NAME).unwrap();
    assert_eq!(font.index, 0);
    assert_eq!(font.bytes.as_slice(), BYTES);
    let error = catalog.load(&POSTSCRIPT_NAME.to_lowercase()).unwrap_err();
    assert_eq!(error.code(), ErrorCode::FontNotFound);
    assert_eq!(
        serde_json::to_value(error).unwrap()["detail"],
        POSTSCRIPT_NAME.to_lowercase()
    );
}

#[test]
fn versioned_embedding_permissions_are_read_from_the_font_bytes() {
    use crate::test_fonts::with_permissions;

    let cases = [
        (0, 0x0000, true),
        (0, 0x0002, false),
        (0, 0x0108, true),
        (0, 0x0204, true),
        (1, 0x0001, false),
        (1, 0x0108, true),
        (1, 0x0204, true),
        (1, 0x0006, true),
        (2, 0x0009, false),
        (2, 0x0002, false),
        (2, 0x0004, true),
        (2, 0x0008, true),
        (2, 0x0006, true),
        (2, 0x000a, true),
        (2, 0x000e, true),
        (2, 0x0108, false),
        (2, 0x0200, false),
        (2, 0x0208, false),
        (3, 0x0000, true),
        (3, 0x0002, false),
        (3, 0x0004, true),
        (3, 0x0008, true),
        (3, 0x0006, false),
        (3, 0x000a, false),
        (3, 0x8008, true),
        (4, 0x000c, false),
        (4, 0x0100, false),
        (4, 0x0200, false),
    ];
    for (version, flags, allowed) in cases {
        let bytes = with_permissions(version, flags);
        let (face, metadata) = parse_face(&bytes, 0).unwrap();
        let result = availability(&face, &metadata);
        assert_eq!(
            result.is_ok(),
            allowed,
            "version {version}, fsType {flags:#06x}"
        );
        if let Err(error) = result {
            assert_eq!(error.code, ErrorCode::FontNotEmbeddable);
            assert!(!error.detail.is_empty());
        }
    }
    assert!(embedding_permission(None).is_err());
    assert!(embedding_permission(Some(&[0; 9])).is_err());
}

#[test]
fn duplicate_postscript_names_use_path_then_collection_index() {
    let directory = tempdir().unwrap();
    let first = test_fonts::with_permissions(4, 0x0002);
    let second = test_fonts::with_permissions(4, 0x0000);
    fs::write(directory.path().join("z.ttf"), &second).unwrap();
    let first_path = directory.path().join("a.ttc");
    fs::write(&first_path, test_fonts::collection(&[first, second])).unwrap();
    let catalog = FontCatalog::new(FontSource::Directory(directory.path().to_owned()));
    let fonts = catalog.list();
    assert_eq!(fonts.len(), 1);
    let font = &fonts[0];
    assert_eq!(
        Path::new(&font.path).canonicalize().unwrap(),
        first_path.canonicalize().unwrap()
    );
    assert_eq!(font.index, 0);
    assert!(!font.embeddable);
    assert_eq!(font.unavailable_reason, Some(ErrorCode::FontNotEmbeddable));
    let error = catalog.load(POSTSCRIPT_NAME).unwrap_err();
    assert_eq!(error.code(), ErrorCode::FontNotEmbeddable);
    assert_eq!(
        serde_json::to_value(error).unwrap()["detail"],
        "フォントの埋め込みが制限されています。"
    );
}

#[test]
fn unsupported_formats_and_missing_permissions_are_reported() {
    let cases = [
        (
            test_fonts::with_tables(&[*b"OS/2"], &[]),
            ErrorCode::FontNotEmbeddable,
        ),
        (
            test_fonts::with_tables(&[], &[(*b"fvar", &[0, 1])]),
            ErrorCode::FontUnsupported,
        ),
        (
            test_fonts::with_tables(&[*b"glyf", *b"loca"], &[]),
            ErrorCode::FontUnsupported,
        ),
    ];
    for (bytes, expected) in cases {
        let (face, metadata) = parse_face(&bytes, 0).unwrap();
        assert_eq!(availability(&face, &metadata).unwrap_err().code, expected);
    }
    let (face, _) = parse_face(BYTES, 0).unwrap();
    assert!(face.raw_face().table(Tag::from_bytes(b"fvar")).is_none());
}

#[test]
fn environment_override_is_limited_to_test_hooks_builds() {
    const CHILD_MARKER: &str = "PDFSTAMP_TEST_FONT_DIR_CHILD";
    if std::env::var_os(CHILD_MARKER).is_some() {
        let configured = FontSource::configured();
        if cfg!(feature = "test-hooks") {
            assert_eq!(configured, FontSource::Directory(PathBuf::from(DIRECTORY)));
            let fonts = FontCatalog::new(configured).list();
            assert_eq!(fonts.len(), 1);
            assert_eq!(fonts[0].postscript_name, POSTSCRIPT_NAME);
        } else {
            assert_eq!(configured, FontSource::System);
        }
        return;
    }

    let result = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "fonts::tests::environment_override_is_limited_to_test_hooks_builds",
        ])
        .env(CHILD_MARKER, "1")
        .env("PDFSTAMP_TEST_FONT_DIR", DIRECTORY)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
    assert!(String::from_utf8_lossy(&result.stdout).contains("1 passed"));
}

#[test]
#[ignore = "manual check with installed fonts"]
fn inspect_installed_fonts() {
    let start = std::time::Instant::now();
    let catalog = FontCatalog::new(FontSource::System);
    let fonts = catalog.list();
    let embeddable = fonts.iter().filter(|font| font.embeddable).count();
    assert!(embeddable > 0);
    assert!(fonts.iter().all(|font| Path::new(&font.path).is_file()));
    println!(
        "{} faces, {embeddable} embeddable, {:?}",
        fonts.len(),
        start.elapsed()
    );
    for font in fonts.iter().filter(|font| {
        matches!(
            font.postscript_name.as_str(),
            "HiraginoSans-W3" | "YuGo-Medium" | "BIZUDGothic-Regular" | "Osaka" | "AppleColorEmoji"
        )
    }) {
        println!(
            "{}: {} ({:?})",
            font.postscript_name, font.family, font.unavailable_reason
        );
    }
    if let Some(font) = fonts
        .iter()
        .find(|font| font.postscript_name == "HiraginoSans-W3")
    {
        let data = catalog.load(&font.postscript_name).unwrap();
        let shaped = crate::text_layout::layout(&data, "透かし123").unwrap();
        println!(
            "Japanese shaping: {} ({} glyphs)",
            font.postscript_name,
            shaped.glyphs.len()
        );
    }
    if let Some(font) = fonts
        .iter()
        .find(|font| font.postscript_name == "AppleColorEmoji" && font.embeddable)
    {
        let data = catalog.load(&font.postscript_name).unwrap();
        assert!(crate::text_layout::layout(&data, "123").is_ok());
        assert_eq!(
            crate::text_layout::layout(&data, "😀").unwrap_err().code(),
            ErrorCode::FontUnsupported
        );
        println!(
            "{}: monochrome digits accepted, bitmap emoji rejected",
            font.postscript_name
        );
    }
}

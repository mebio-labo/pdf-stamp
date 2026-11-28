#![forbid(unsafe_code)]

use std::collections::HashSet;
use std::fs;
use std::path::Path;
#[cfg(any(test, feature = "test-hooks"))]
use std::path::PathBuf;
use std::sync::Arc;

use fontdb::{Database, FaceInfo, Source, Style};
use rustybuzz::ttf_parser::{Face, GlyphId, RasterImageFormat, Tag};
use serde::Serialize;
use skrifa::{FontRef, MetadataProvider, string::StringId};

use crate::error::{Error, ErrorCode};
use crate::platform_fs;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum FontSource {
    System,
    #[cfg(any(test, feature = "test-hooks"))]
    Directory(PathBuf),
}

impl FontSource {
    pub(crate) fn configured() -> Self {
        #[cfg(feature = "test-hooks")]
        if let Some(directory) = std::env::var_os("PDFSTAMP_TEST_FONT_DIR") {
            return Self::Directory(PathBuf::from(directory));
        }
        Self::System
    }
}

#[derive(Debug, Serialize)]
pub(crate) struct FontInfo {
    pub(crate) postscript_name: String,
    pub(crate) family: String,
    pub(crate) family_en: String,
    pub(crate) full_name: String,
    pub(crate) weight: u16,
    pub(crate) italic: bool,
    pub(crate) path: String,
    pub(crate) index: u32,
    pub(crate) embeddable: bool,
    pub(crate) unavailable_reason: Option<ErrorCode>,
}

#[derive(Debug)]
pub(crate) struct FontData {
    pub(crate) bytes: Arc<Vec<u8>>,
    pub(crate) index: u32,
}

pub(crate) struct FontCatalog {
    database: Database,
}

impl FontCatalog {
    pub(crate) fn new(source: FontSource) -> Self {
        let mut database = Database::new();
        match source {
            FontSource::System => {
                database.load_system_fonts();
                if let Some(directory) = platform_fs::redirected_user_font_directory() {
                    database.load_fonts_dir(directory);
                }
            }
            #[cfg(any(test, feature = "test-hooks"))]
            FontSource::Directory(directory) => database.load_fonts_dir(directory),
        }
        Self { database }
    }

    pub(crate) fn list(&self) -> Vec<FontInfo> {
        let mut faces: Vec<_> = self.file_faces().collect();
        faces.sort_unstable_by_key(|face| face.order());
        let mut names = HashSet::new();
        faces.retain(|face| names.insert(face.info.post_script_name.as_str()));

        let mut result = Vec::with_capacity(faces.len());
        for file in faces.chunk_by(|left, right| left.path == right.path) {
            // All faces in a collection share the same file data.
            if let Ok(bytes) = fs::read(file[0].path) {
                result.extend(file.iter().map(|face| face.describe(&bytes)));
            }
        }
        result.sort_unstable_by(|left, right| {
            (
                &left.family,
                left.weight,
                left.italic,
                &left.postscript_name,
            )
                .cmp(&(
                    &right.family,
                    right.weight,
                    right.italic,
                    &right.postscript_name,
                ))
        });
        result
    }

    pub(crate) fn load(&self, postscript_name: &str) -> Result<FontData, Error> {
        let face = self
            .file_faces()
            .filter(|face| face.info.post_script_name == postscript_name)
            .min_by_key(|face| face.order())
            .ok_or_else(|| Error::with_detail(ErrorCode::FontNotFound, postscript_name))?;
        let bytes = fs::read(face.path).map_err(|error| {
            Error::with_detail(
                ErrorCode::FontUnsupported,
                format!("フォントファイルを読み込めませんでした。\n{error}"),
            )
        })?;
        let index = face.info.index;
        let (parsed, metadata) = parse_face(&bytes, index).map_err(Unavailable::into_error)?;
        // The file can change between scanning its names and reading its bytes.
        if !metadata
            .localized_strings(StringId::POSTSCRIPT_NAME)
            .any(|name| name.chars().eq(postscript_name.chars()))
        {
            return Err(Error::with_detail(ErrorCode::FontNotFound, postscript_name));
        }
        availability(&parsed, &metadata).map_err(Unavailable::into_error)?;
        Ok(FontData {
            bytes: Arc::new(bytes),
            index,
        })
    }

    fn file_faces(&self) -> impl Iterator<Item = FileFace<'_>> {
        self.database.faces().filter_map(|info| {
            let Source::File(path) = &info.source else {
                return None;
            };
            (!info.post_script_name.is_empty()).then_some(FileFace { path, info })
        })
    }
}

struct FileFace<'a> {
    path: &'a Path,
    info: &'a FaceInfo,
}

impl<'a> FileFace<'a> {
    fn order(&self) -> (&'a Path, u32) {
        (self.path, self.info.index)
    }

    fn describe(&self, bytes: &[u8]) -> FontInfo {
        let parsed = parse_face(bytes, self.info.index);
        let metadata = parsed.as_ref().ok().map(|(_, metadata)| metadata);
        let fallback = self
            .info
            .families
            .first()
            .map_or(self.info.post_script_name.as_str(), |(name, _)| {
                name.as_str()
            });
        let (family, family_en, full_name) =
            face_names(metadata, fallback, &self.info.post_script_name);
        let unavailable_reason = parsed
            .and_then(|(face, metadata)| availability(&face, &metadata))
            .err()
            .map(|failure| failure.code);

        FontInfo {
            postscript_name: self.info.post_script_name.clone(),
            family,
            family_en,
            full_name,
            weight: self.info.weight.0.clamp(100, 900),
            italic: self.info.style != Style::Normal,
            path: self.path.to_string_lossy().into_owned(),
            index: self.info.index,
            embeddable: unavailable_reason.is_none(),
            unavailable_reason,
        }
    }
}

fn face_names(
    metadata: Option<&FontRef<'_>>,
    fallback_family: &str,
    postscript_name: &str,
) -> (String, String, String) {
    let family_ids = [StringId::TYPOGRAPHIC_FAMILY_NAME, StringId::FAMILY_NAME];
    let full_name_ids = [StringId::FULL_NAME];
    let find = |ids: &[StringId], language: Option<&str>| {
        let metadata = metadata?;
        ids.iter()
            .flat_map(|id| metadata.localized_strings(*id))
            .filter(|name| match language {
                Some(language) => name
                    .language()
                    .and_then(|tag| tag.split('-').next())
                    .is_some_and(|primary| primary.eq_ignore_ascii_case(language)),
                None => name.language().is_none(),
            })
            .map(|name| name.to_string())
            .find(|name| !name.is_empty())
    };
    let family_en = find(&family_ids, Some("en"));
    let family = find(&family_ids, Some("ja"))
        .or_else(|| family_en.clone())
        .or_else(|| find(&family_ids, None))
        .unwrap_or_else(|| fallback_family.to_owned());
    let full_name = find(&full_name_ids, Some("ja"))
        .or_else(|| find(&full_name_ids, Some("en")))
        .or_else(|| find(&full_name_ids, None))
        .unwrap_or_else(|| postscript_name.to_owned());
    (family, family_en.unwrap_or_default(), full_name)
}

#[derive(Debug)]
struct Unavailable {
    code: ErrorCode,
    detail: &'static str,
}

impl Unavailable {
    fn unsupported(detail: &'static str) -> Self {
        Self {
            code: ErrorCode::FontUnsupported,
            detail,
        }
    }

    fn into_error(self) -> Error {
        Error::with_detail(self.code, self.detail)
    }
}

fn parse_face(bytes: &[u8], index: u32) -> Result<(Face<'_>, FontRef<'_>), Unavailable> {
    let malformed = || Unavailable::unsupported("フォントのデータを解釈できませんでした。");
    let face = Face::parse(bytes, index).map_err(|_| malformed())?;
    let metadata = FontRef::from_index(bytes, index).map_err(|_| malformed())?;
    Ok((face, metadata))
}

fn availability(face: &Face<'_>, metadata: &FontRef<'_>) -> Result<(), Unavailable> {
    if face.raw_face().table(Tag::from_bytes(b"fvar")).is_some() {
        return Err(Unavailable::unsupported(
            "可変フォントには対応していません。",
        ));
    }
    let tables = face.tables();
    if (tables.glyf.is_none() && tables.cff.is_none()) || !has_outline_glyph(face, metadata) {
        return Err(Unavailable::unsupported(
            "通常のアウトラインを持つ字形がありません。",
        ));
    }
    embedding_permission(face.raw_face().table(Tag::from_bytes(b"OS/2"))).map_err(|detail| {
        Unavailable {
            code: ErrorCode::FontNotEmbeddable,
            detail,
        }
    })
}

fn has_outline_glyph(face: &Face<'_>, metadata: &FontRef<'_>) -> bool {
    let charmap = metadata.charmap();
    let mut mappings = charmap.mappings().peekable();
    if mappings.peek().is_some() {
        // A palette layer may have an outline even when no character can draw it normally.
        return mappings
            .filter_map(|(_, glyph)| u16::try_from(glyph.to_u32()).ok())
            .any(|glyph| ordinary_outline(face, GlyphId(glyph)));
    }
    // Skrifa only exposes mappings for the common Unicode cmap formats.
    (1..face.number_of_glyphs()).any(|glyph| ordinary_outline(face, GlyphId(glyph)))
}

fn ordinary_outline(face: &Face<'_>, glyph: GlyphId) -> bool {
    glyph.0 != 0 && face.glyph_bounding_box(glyph).is_some() && !unsupported_glyph(face, glyph)
}

pub(crate) fn unsupported_glyph(face: &Face<'_>, glyph: GlyphId) -> bool {
    face.is_color_glyph(glyph)
        || face.glyph_svg_image(glyph).is_some()
        || face
            .glyph_raster_image(glyph, u16::MAX)
            .is_some_and(|image| {
                matches!(
                    image.format,
                    RasterImageFormat::PNG | RasterImageFormat::BitmapPremulBgra32
                ) || face.glyph_bounding_box(glyph).is_none()
            })
}

fn embedding_permission(table: Option<&[u8]>) -> Result<(), &'static str> {
    let table = table.ok_or("OS/2テーブルがありません。")?;
    let (Some(version), Some(flags)) = (
        table.first_chunk::<2>(),
        table.get(8..10).and_then(|bytes| bytes.first_chunk::<2>()),
    ) else {
        return Err("OS/2テーブルの埋め込み権限を読み取れませんでした。");
    };
    let version = u16::from_be_bytes(*version);
    let flags = u16::from_be_bytes(*flags);
    let permissions = flags & 0x000e;

    if flags & 1 != 0 {
        return Err("埋め込み権限の予約ビットが設定されています。");
    }
    if version >= 3 && permissions.count_ones() > 1 {
        return Err("複数の埋め込み権限が同時に設定されています。");
    }
    if version >= 2 && flags & 0x0100 != 0 {
        return Err("フォントのサブセット化が許可されていません。");
    }
    if version >= 2 && flags & 0x0200 != 0 {
        return Err("ビットマップだけの埋め込みが許可されています。");
    }
    // Before version 3, Preview & Print or Editable overrides Restricted License.
    if permissions == 0x0002 {
        return Err("フォントの埋め込みが制限されています。");
    }
    Ok(())
}

#[cfg(test)]
mod tests;

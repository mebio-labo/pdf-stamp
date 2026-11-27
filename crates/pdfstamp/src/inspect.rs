#![forbid(unsafe_code)]

use std::collections::HashSet;
use std::ffi::{CStr, CString};

use crate::error::{Error, ErrorCode, Warning};
use crate::geometry::PageGeometry;
use crate::qpdf::{Document, Failure, Kind, Object};

pub(crate) struct Inspected<'a> {
    pub(crate) document: Document<'a>,
    pub(crate) pages: Vec<PageGeometry>,
}

pub(crate) fn inspect<'a>(bytes: &'a [u8], filename: &str) -> Result<Inspected<'a>, Error> {
    let description = CString::new(filename).map_err(|_| {
        Error::with_detail(
            ErrorCode::InputNotPdf,
            "入力ファイル名を qpdf に渡せません。",
        )
    })?;
    let document = Document::read(bytes, &description).map_err(|error| {
        if error.encrypted {
            Error::new(ErrorCode::InputEncrypted)
        } else {
            Error::with_detail(ErrorCode::InputNotPdf, error.failure.to_string())
        }
    })?;
    if document.encrypted().map_err(unsupported)? {
        return Err(Error::new(ErrorCode::InputEncrypted));
    }
    // qpdf's page cache replaces a missing or malformed MediaBox with US Letter. Record such
    // boxes before the cache is built, then report them in the normal page validation order.
    let original_media_issue = document.root().and_then(|root| {
        let mut scan = MediaScan::default();
        scan.first_issue(&root.key(c"/Pages")?, MediaBox::Missing, 0)
    });
    let count = document.page_count().map_err(unsupported)?;
    if count == 0 {
        return Err(unsupported("ページがありません。"));
    }
    check_catalog(&document.root().map_err(unsupported)?)?;
    document.push_inherited_attributes().map_err(unsupported)?;
    let original_media_issue = original_media_issue.map_err(unsupported)?;
    let pages = (0..count)
        .map(|index| {
            let number = index + 1;
            if let Some((page, reason)) = original_media_issue
                && page == number
            {
                return Err(unsupported(format!("{number}ページ目: {reason}")));
            }
            page_geometry(&document, index)
                .map_err(|error| unsupported(format!("{number}ページ目: {error}")))
        })
        .collect::<Result<_, _>>()?;
    Ok(Inspected { document, pages })
}

pub(crate) fn repair_warning(document: &Document<'_>) -> Option<Warning> {
    let mut warnings = document.warnings().peekable();
    warnings.peek()?;
    Some(Warning::input_repaired(warnings))
}

fn unsupported(detail: impl ToString) -> Error {
    Error::with_detail(ErrorCode::InputUnsupported, detail.to_string())
}

fn check_catalog(root: &Object<'_>) -> Result<(), Error> {
    let permissions = root.key(c"/Perms").map_err(unsupported)?;
    if permissions.kind().map_err(unsupported)? == Kind::Dictionary {
        for key in [c"/DocMDP", c"/UR3", c"/UR"] {
            if permissions
                .key(key)
                .and_then(|object| object.kind())
                .map_err(unsupported)?
                == Kind::Dictionary
            {
                return Err(Error::new(ErrorCode::InputSigned));
            }
        }
    }
    let form = root.key(c"/AcroForm").map_err(unsupported)?;
    if form.kind().map_err(unsupported)? != Kind::Dictionary {
        return Ok(());
    }
    let fields = form.key(c"/Fields").map_err(unsupported)?;
    if fields.kind().map_err(unsupported)? == Kind::Array {
        let mut seen = HashSet::new();
        for index in 0..fields.array_len().map_err(unsupported)? {
            let field = fields.item(index).map_err(unsupported)?;
            if signed_field(&field, false, 0, &mut seen).map_err(unsupported)? {
                return Err(Error::new(ErrorCode::InputSigned));
            }
        }
    }
    if form
        .key(c"/XFA")
        .and_then(|xfa| xfa.kind())
        .map_err(unsupported)?
        != Kind::Null
    {
        return Err(unsupported("XFA フォームを含んでいます。"));
    }
    Ok(())
}

fn signed_field(
    field: &Object<'_>,
    inherited_sig: bool,
    depth: usize,
    seen: &mut HashSet<((i32, i32), bool)>,
) -> Result<bool, Failure> {
    if field.kind()? != Kind::Dictionary {
        return Ok(false);
    }
    if depth > 100 {
        return Err(Failure::new("フォームフィールドの階層が深すぎます。"));
    }
    let field_type = field.key(c"/FT")?;
    let is_sig = if field_type.kind()? == Kind::Null {
        inherited_sig
    } else {
        field_type.is_name(c"/Sig")?
    };
    // A malformed form can share a child between parents with different inherited /FT values.
    if let Some(id) = field.indirect_id()?
        && !seen.insert((id, is_sig))
    {
        return Ok(false);
    }
    if is_sig && field.key(c"/V")?.kind()? != Kind::Null {
        return Ok(true);
    }
    let kids = field.key(c"/Kids")?;
    if kids.kind()? == Kind::Array {
        for index in 0..kids.array_len()? {
            if signed_field(&kids.item(index)?, is_sig, depth + 1, seen)? {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

fn page_geometry(document: &Document<'_>, index: usize) -> Result<PageGeometry, Failure> {
    let page = document.page(index)?;
    let media =
        page_box(&page, c"/MediaBox")?.ok_or_else(|| Failure::new("MediaBox がありません。"))?;
    let crop = page_box(&page, c"/CropBox")?;
    let rotate = page.key(c"/Rotate")?;
    let rotate = if rotate.kind()? == Kind::Null {
        None
    } else {
        Some(
            rotate
                .integer()?
                .ok_or_else(|| Failure::new("Rotate は整数である必要があります。"))?,
        )
    };
    let user_unit = page.key(c"/UserUnit")?;
    let user_unit = if user_unit.kind()? == Kind::Null {
        None
    } else {
        Some(
            user_unit
                .number()?
                .ok_or_else(|| Failure::new("UserUnit は数値である必要があります。"))?,
        )
    };
    PageGeometry::new(media, crop, rotate, user_unit).map_err(Failure::new)
}

fn page_box(page: &Object<'_>, key: &CStr) -> Result<Option<[f64; 4]>, Failure> {
    let object = page.key(key)?;
    if object.kind()? == Kind::Null {
        return Ok(None);
    }
    box_coordinates(&object)?.map(Some).ok_or_else(|| {
        Failure::new(format!(
            "{} は4つの数値からなる配列である必要があります。",
            key.to_string_lossy()
        ))
    })
}

fn box_coordinates(object: &Object<'_>) -> Result<Option<[f64; 4]>, Failure> {
    if object.kind()? != Kind::Array || object.array_len()? != 4 {
        return Ok(None);
    }
    let mut coordinates = [0.0; 4];
    for (index, coordinate) in (0..4).zip(&mut coordinates) {
        let Some(value) = object.item(index)?.number()? else {
            return Ok(None);
        };
        *coordinate = value;
    }
    Ok(Some(coordinates))
}

#[derive(Clone, Copy)]
enum MediaBox {
    Missing,
    Invalid,
    Valid,
}

#[derive(Default)]
struct MediaScan {
    pages: usize,
    visited_nodes: HashSet<(i32, i32)>,
}

impl MediaScan {
    fn first_issue(
        &mut self,
        node: &Object<'_>,
        inherited: MediaBox,
        depth: usize,
    ) -> Result<Option<(usize, &'static str)>, Failure> {
        if node.kind()? != Kind::Dictionary {
            return Ok(None);
        }
        // qpdf also checks depth and cycles when it builds the page cache.
        if depth > 100 {
            return Err(Failure::new("ページツリーの階層が深すぎます。"));
        }
        let object = node.key(c"/MediaBox")?;
        let media = match object.kind()? {
            Kind::Null => inherited,
            Kind::Array if box_coordinates(&object)?.is_some() => MediaBox::Valid,
            _ => MediaBox::Invalid,
        };
        let kids = node.key(c"/Kids")?;
        match kids.kind()? {
            Kind::Array => {
                if let Some(id) = node.indirect_id()?
                    && !self.visited_nodes.insert(id)
                {
                    return Err(Failure::new("ページツリーが循環しています。"));
                }
                for index in 0..kids.array_len()? {
                    if let Some(issue) = self.first_issue(&kids.item(index)?, media, depth + 1)? {
                        return Ok(Some(issue));
                    }
                }
            }
            Kind::Null => {
                self.pages += 1;
                let reason = match media {
                    MediaBox::Missing => "MediaBox がありません。",
                    MediaBox::Invalid => "MediaBox は4つの数値からなる配列である必要があります。",
                    MediaBox::Valid => return Ok(None),
                };
                return Ok(Some((self.pages, reason)));
            }
            _ => {}
        }
        Ok(None)
    }
}

#[cfg(test)]
#[path = "inspect_tests.rs"]
mod tests;

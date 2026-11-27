#![forbid(unsafe_code)]

use std::ffi::CString;

use crate::error::Error;
use crate::geometry::{DisplayPage, PageGeometry};
use crate::qpdf::{Document, Failure, Kind, Object};
use crate::watermark_pdf::WatermarkPdf;

pub(crate) fn apply<'a>(
    mut input: Document<'a>,
    pages: &[PageGeometry],
    watermark: &'a WatermarkPdf,
) -> Result<Document<'a>, Error> {
    let source = Document::read(&watermark.bytes, c"透かしPDF").map_err(|error| error.failure)?;
    source.push_inherited_attributes()?;
    if pages.len() != input.page_count()?
        || pages.len() != watermark.page_map.len()
        || watermark.pages.len() != source.page_count()?
    {
        return Err(Failure::new("入力PDFと透かしPDFのページ対応が正しくありません。").into());
    }
    input.attach_source(source)?;
    apply_pages(&input, pages, watermark)?;
    Ok(input)
}

fn apply_pages(
    input: &Document<'_>,
    pages: &[PageGeometry],
    watermark: &WatermarkPdf,
) -> Result<(), Failure> {
    let source = input.source()?;
    let forms: Vec<_> = watermark
        .pages
        .iter()
        .enumerate()
        .map(|(index, display)| {
            let page = source.page(index)?;
            make_form(input, &page, *display)
        })
        .collect::<Result<_, _>>()?;
    let before = input.stream(b"q\n")?;
    for (index, (geometry, &form_index)) in pages.iter().zip(&watermark.page_map).enumerate() {
        let form = forms
            .get(form_index)
            .ok_or_else(|| Failure::new("対応する透かしページがありません。"))?;
        let page = input.page(index)?;
        add_to_page(input, &page, geometry.display_to_page, &before, form)?;
    }
    Ok(())
}

fn make_form<'a>(
    input: &'a Document<'_>,
    page: &Object<'_>,
    display: DisplayPage,
) -> Result<Object<'a>, Failure> {
    let resources = page.key(c"/Resources")?;
    if resources.kind()? != Kind::Dictionary {
        return Err(Failure::new("透かしPDFの Resources が辞書ではありません。"));
    }
    let copied = if resources.indirect_id()?.is_some() {
        input.copy_foreign(&resources)?
    } else {
        input.copy_foreign(&resources.make_indirect()?)?
    };
    let form = input.stream(&page.page_contents()?)?;
    let dict = form.stream_dictionary()?;
    let bbox = CString::new(format!("[0 0 {} {}]", display.width, display.height))
        .map_err(|_| Failure::new("透かしの BBox を表現できません。"))?;
    dict.replace(c"/Type", &input.name(c"/XObject")?)?;
    dict.replace(c"/Subtype", &input.name(c"/Form")?)?;
    dict.replace(c"/BBox", &input.parse(&bbox)?)?;
    dict.replace(c"/Resources", &copied)?;
    Ok(form)
}

fn add_to_page(
    input: &Document<'_>,
    page: &Object<'_>,
    matrix: [f64; 6],
    before: &Object<'_>,
    form: &Object<'_>,
) -> Result<(), Failure> {
    let resources = dictionary_at(input, page, c"/Resources")?;
    let xobjects = dictionary_at(input, &resources, c"/XObject")?;
    let name = register_form(&xobjects, form)?;
    let name = name.to_string_lossy();

    let [a, b, c, d, e, f] = matrix.map(pdf_number);
    let instructions = format!(
        "\nQ\nq\n/Artifact <</Type /Pagination /Subtype /Watermark>> BDC\n{a} {b} {c} {d} {e} {f} cm\n{name} Do\nEMC\nQ\n"
    );
    let after = input.stream(instructions.as_bytes())?;
    let original = page.key(c"/Contents")?;
    let contents = input.array()?;
    contents.append(before)?;
    match original.kind()? {
        Kind::Null => {}
        Kind::Stream => contents.append(&original)?,
        Kind::Array => {
            for index in 0..original.array_len()? {
                contents.append(&original.item(index)?)?;
            }
        }
        _ => {
            return Err(Failure::new(
                "ページの Contents がストリームまたは配列ではありません。",
            ));
        }
    }
    contents.append(&after)?;
    page.replace(c"/Contents", &contents)
}

fn register_form(xobjects: &Object<'_>, form: &Object<'_>) -> Result<CString, Failure> {
    for index in 0..=usize::MAX {
        let name = CString::new(format!("/PdfStampWm{index}"))
            .map_err(|_| Failure::new("透かし XObject の名前を表現できません。"))?;
        if !xobjects.has_key(&name)? {
            xobjects.replace(&name, form)?;
            return Ok(name);
        }
    }
    Err(Failure::new("透かし XObject の名前を割り当てられません。"))
}

fn dictionary_at<'a>(
    input: &'a Document<'_>,
    parent: &Object<'a>,
    key: &std::ffi::CStr,
) -> Result<Object<'a>, Failure> {
    let existing = parent.key(key)?;
    match existing.kind()? {
        Kind::Dictionary => Ok(existing),
        Kind::Null => {
            let dictionary = input.dictionary()?;
            parent.replace(key, &dictionary)?;
            Ok(dictionary)
        }
        _ => Err(Failure::new(format!(
            "{} が辞書ではありません。",
            key.to_string_lossy()
        ))),
    }
}

fn pdf_number(value: f64) -> String {
    let fixed = format!("{value:.6}");
    let trimmed = fixed.trim_end_matches('0').trim_end_matches('.');
    if trimmed == "-0" { "0" } else { trimmed }.to_owned()
}

#[cfg(test)]
#[path = "overlay_tests.rs"]
mod tests;

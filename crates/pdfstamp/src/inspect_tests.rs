use super::{inspect, repair_warning};
use crate::error::ErrorCode::*;
use crate::qpdf::Document;
use crate::watermark_pdf::blank_pdf;
use std::ffi::{CStr, CString};

fn fixture(attributes: &[(&CStr, &CStr)]) -> Vec<u8> {
    let blank = blank_pdf(&[(120.0, 200.0)]);
    let pdf = Document::read(&blank, c"fixture").unwrap();
    let root = pdf.root().unwrap();
    for &(key, value) in attributes {
        root.replace(key, &pdf.parse(value).unwrap()).unwrap();
    }
    pdf.write_unencrypted().unwrap()
}

fn code(bytes: &[u8]) -> Option<crate::error::ErrorCode> {
    inspect(bytes, "input.pdf").err().map(|error| error.code())
}

#[test]
fn detects_catalog_signature_permissions_by_key_and_type() {
    for permissions in [
        c"<< /DocMDP << /Type /Sig >> >>",
        c"<< /UR3 << >> >>",
        c"<< /UR << >> >>",
    ] {
        assert_eq!(
            code(&fixture(&[(c"/Perms", permissions)])),
            Some(InputSigned)
        );
    }
    for permissions in [
        c"<< >>",
        c"<< /Other << >> /DocMDP 42 /UR3 /Sig /UR null >>",
        c"/Sig",
    ] {
        assert_eq!(code(&fixture(&[(c"/Perms", permissions)])), None);
    }
}

#[test]
fn finds_non_null_signatures_and_inherits_ft_through_kids() {
    for form in [
        c"<< /Fields [<< /FT /Sig /V << /Type /Sig >> >>] >>",
        c"<< /Fields [<< /FT /Sig /V false >>] >>",
        c"<< /Fields [<< /FT /Sig /Kids [<< /Kids [<< /V << >> >>] >>] >>] >>",
    ] {
        assert_eq!(
            code(&fixture(&[
                (c"/Perms", c"<< /DocMDP 42 >>"),
                (c"/AcroForm", form)
            ])),
            Some(InputSigned)
        );
    }
    for form in [
        c"<< /Fields [<< /FT /Sig >> << /FT /Sig /V null >>] >>",
        c"<< /Fields [<< /FT /Sig /Kids [<< /FT /Tx /V (text) >>] >>] >>",
        c"<< /Fields [<< /FT /Tx /V (text) >>] >>",
    ] {
        assert_eq!(code(&fixture(&[(c"/AcroForm", form)])), None);
    }
}

#[test]
fn terminates_cyclic_kids_and_rejects_excessive_depth() {
    let source = blank_pdf(&[(120.0, 200.0)]);
    let pdf = Document::read(&source, c"fixture").unwrap();
    let form = pdf.dictionary().unwrap();
    let fields = pdf.array().unwrap();
    let field = pdf
        .parse(c"<< /FT /Sig >>")
        .unwrap()
        .make_indirect()
        .unwrap();
    fields.append(&field).unwrap();
    let kids = pdf.array().unwrap();
    kids.append(&field).unwrap();
    field.replace(c"/Kids", &kids).unwrap();
    form.replace(c"/Fields", &fields).unwrap();
    pdf.root().unwrap().replace(c"/AcroForm", &form).unwrap();
    assert_eq!(code(&pdf.write_unencrypted().unwrap()), None);

    let mut deep = "<< >>".to_owned();
    for _ in 0..101 {
        deep = format!("<< /Kids [{deep}] >>");
    }
    let form = CString::new(format!("<< /Fields [{deep}] >>")).unwrap();
    assert_eq!(
        code(&fixture(&[(c"/AcroForm", &form)])),
        Some(InputUnsupported)
    );
}

#[test]
fn rejects_xfa_regardless_of_needs_rendering_and_checks_signature_first() {
    for attributes in [
        vec![(c"/AcroForm", c"<< /XFA [(template) (xml)] >>")],
        vec![
            (c"/AcroForm", c"<< /XFA [(template) (xml)] >>"),
            (c"/NeedsRendering", c"false"),
        ],
        vec![
            (c"/AcroForm", c"<< /XFA [] >>"),
            (c"/NeedsRendering", c"true"),
        ],
    ] {
        assert_eq!(code(&fixture(&attributes)), Some(InputUnsupported));
    }
    assert_eq!(
        code(&fixture(&[(c"/AcroForm", c"<< /Fields [] /XFA null >>")])),
        None
    );
    assert_eq!(
        code(&fixture(&[(
            c"/AcroForm",
            c"<< /Fields [<< /FT /Sig /V << >> >>] /XFA [] >>"
        )])),
        Some(InputSigned)
    );
}

#[test]
fn continues_after_qpdf_repairs_the_xref() {
    fn break_xref(mut bytes: Vec<u8>) -> Vec<u8> {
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

    let unsigned = break_xref(fixture(&[]));
    let inspected = inspect(&unsigned, "repaired.pdf").ok().unwrap();
    let warning = repair_warning(&inspected.document).unwrap();
    let json = serde_json::to_value(warning).unwrap();
    assert_eq!(json["code"], "INPUT_REPAIRED");
    assert!(json["detail"].as_str().unwrap().contains("repaired.pdf"));
    let signed = break_xref(fixture(&[(c"/Perms", c"<< /UR << >> >>")]));
    assert_eq!(code(&signed), Some(InputSigned));
    let xfa = break_xref(fixture(&[(c"/AcroForm", c"<< /XFA [] >>")]));
    assert_eq!(code(&xfa), Some(InputUnsupported));
}

#[test]
fn distinguishes_non_pdf_from_encrypted_pdf_with_either_user_password() {
    assert_eq!(code(b"not a PDF"), Some(InputNotPdf));
    let blank = fixture(&[]);
    let document = Document::read(&blank, c"fixture").unwrap();
    for user in [c"", c"required-for-reading"] {
        let mut options = crate::protect::encryption(c"owner");
        options.user = user;
        let encrypted = document.write_r6(options).unwrap();
        assert_eq!(code(&encrypted), Some(InputEncrypted));
    }
}

#[test]
fn reports_bad_page_values_with_the_one_based_page_number() {
    let blank = blank_pdf(&[(120.0, 200.0); 2]);
    for (key, value) in [
        (c"/MediaBox", c"null"),
        (c"/MediaBox", c"[0 0 /Bad 40]"),
        (c"/CropBox", c"[900 900 910 910]"),
        (c"/CropBox", c"[0 1 2]"),
        (c"/Rotate", c"45"),
        (c"/Rotate", c"(90)"),
        (c"/UserUnit", c"0"),
        (c"/UserUnit", c"/Bad"),
    ] {
        let document = Document::read(&blank, c"fixture").unwrap();
        let missing_media = key == c"/MediaBox" && value == c"null";
        if missing_media {
            let media = document.parse(c"[0 0 120 200]").unwrap();
            let null = document.parse(c"null").unwrap();
            document
                .page(0)
                .unwrap()
                .replace(c"/MediaBox", &media)
                .unwrap();
            document
                .root()
                .unwrap()
                .key(c"/Pages")
                .unwrap()
                .replace(c"/MediaBox", &null)
                .unwrap();
        }
        document
            .page(1)
            .unwrap()
            .replace(
                key,
                &document
                    .parse(if missing_media {
                        c"[0 0 137 211]"
                    } else {
                        value
                    })
                    .unwrap(),
            )
            .unwrap();
        let mut bytes = document.write_unencrypted().unwrap();
        if missing_media {
            // A qpdf writer can fill in the box itself. Remove the key after making the fixture,
            // keeping every byte offset in its cross-reference table valid.
            let entry = b"/MediaBox [ 0 0 137 211 ]";
            let index = bytes
                .windows(entry.len())
                .position(|window| window == entry)
                .unwrap();
            bytes[index..index + b"/MediaBox".len()].copy_from_slice(b"/OtherBox");
        }
        let error = inspect(&bytes, "input.pdf")
            .err()
            .unwrap_or_else(|| panic!("accepted {key:?} {value:?}"));
        assert_eq!(error.code(), InputUnsupported);
        let json = serde_json::to_value(error).unwrap();
        assert!(
            json["detail"].as_str().unwrap().contains("2ページ目"),
            "{json}"
        );
    }
}

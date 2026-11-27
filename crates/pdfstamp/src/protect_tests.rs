use super::{encryption, verify, write};
use crate::error::ErrorCode::OutputVerificationFailed;
use crate::qpdf::Document;
use crate::watermark_pdf::blank_pdf;

#[test]
fn writes_aes_256_with_verified_permissions() {
    let blank = blank_pdf(&[(120.0, 200.0); 2]);
    let document = Document::read(&blank, c"input").unwrap();
    let output = write(&document, "test owner", 2).unwrap();
    verify(&output, 2).unwrap();

    let reopened = Document::read(&output, c"output").unwrap();
    let encrypt = reopened.trailer().unwrap().key(c"/Encrypt").unwrap();
    let standard = encrypt.key(c"/CF").unwrap().key(c"/StdCF").unwrap();
    assert!(standard.key(c"/CFM").unwrap().is_name(c"/AESV3").unwrap());
    assert_eq!(
        verify(&output, 1).unwrap_err().code(),
        OutputVerificationFailed
    );
}

#[test]
fn rejects_unencrypted_unreadable_and_view_password_protected_output() {
    let blank = blank_pdf(&[(120.0, 200.0)]);
    let document = Document::read(&blank, c"input").unwrap();
    let mut options = encryption(c"owner");
    options.user = c"user";
    let encrypted = document.write_r6(options).unwrap();
    for bytes in [blank.as_slice(), b"not a PDF", encrypted.as_slice()] {
        assert_eq!(
            verify(bytes, 1).unwrap_err().code(),
            OutputVerificationFailed
        );
    }
}

#[test]
fn rejects_r6_when_copying_is_denied_or_annotation_is_allowed() {
    let blank = blank_pdf(&[(120.0, 200.0)]);
    let document = Document::read(&blank, c"input").unwrap();
    let mut no_copy = encryption(c"owner");
    no_copy.permissions.extract = false;
    let mut allow_annotations = encryption(c"owner");
    allow_annotations.permissions.annotate = true;
    for (options, criterion) in [(no_copy, "内容のコピー"), (allow_annotations, "注釈")] {
        let output = document.write_r6(options).unwrap();
        let error = verify(&output, 1).unwrap_err();
        assert_eq!(error.code(), OutputVerificationFailed);
        let error = serde_json::to_value(error).unwrap();
        assert!(
            error["detail"].as_str().unwrap().contains(criterion),
            "{error}"
        );
    }
}

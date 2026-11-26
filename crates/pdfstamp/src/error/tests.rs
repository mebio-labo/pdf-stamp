use serde_json::{json, to_value};

use super::*;

#[test]
fn codes_use_stable_names_and_numbers() {
    let cases = [
        (ErrorCode::InvalidSettings, "INVALID_SETTINGS", 1),
        (ErrorCode::InvalidRequest, "INVALID_REQUEST", 2),
        (ErrorCode::InputNotFound, "INPUT_NOT_FOUND", 10),
        (ErrorCode::InputReadFailed, "INPUT_READ_FAILED", 11),
        (ErrorCode::InputNotPdf, "INPUT_NOT_PDF", 12),
        (ErrorCode::InputEncrypted, "INPUT_ENCRYPTED", 13),
        (ErrorCode::InputSigned, "INPUT_SIGNED", 14),
        (ErrorCode::InputUnsupported, "INPUT_UNSUPPORTED", 15),
        (ErrorCode::FontNotFound, "FONT_NOT_FOUND", 20),
        (ErrorCode::FontNotEmbeddable, "FONT_NOT_EMBEDDABLE", 21),
        (ErrorCode::FontUnsupported, "FONT_UNSUPPORTED", 22),
        (ErrorCode::FontMissingGlyphs, "FONT_MISSING_GLYPHS", 23),
        (ErrorCode::OutputSameAsInput, "OUTPUT_SAME_AS_INPUT", 30),
        (
            ErrorCode::OutputIdentityUnverifiable,
            "OUTPUT_IDENTITY_UNVERIFIABLE",
            31,
        ),
        (ErrorCode::OutputExists, "OUTPUT_EXISTS", 32),
        (ErrorCode::OutputInvalidPath, "OUTPUT_INVALID_PATH", 33),
        (ErrorCode::OutputWriteFailed, "OUTPUT_WRITE_FAILED", 34),
        (ErrorCode::OutputFsUnsupported, "OUTPUT_FS_UNSUPPORTED", 35),
        (ErrorCode::PdfProcessingFailed, "PDF_PROCESSING_FAILED", 40),
        (
            ErrorCode::OutputVerificationFailed,
            "OUTPUT_VERIFICATION_FAILED",
            41,
        ),
        (ErrorCode::OutOfMemory, "OUT_OF_MEMORY", 42),
        (ErrorCode::InternalError, "INTERNAL_ERROR", 90),
    ];
    for (code, name, number) in cases {
        let error = Error::new(code);
        assert_eq!(error.code(), code);
        assert_eq!(error.code_number(), number);
        let value = to_value(error).unwrap();
        assert_eq!(value["code"], name);
        assert_eq!(value["code_number"], number);
        assert!(value["message"].as_str().unwrap().ends_with('。'));
    }
}

#[test]
fn error_details_follow_the_json_contract() {
    let settings = Error::invalid_settings(vec![FieldError {
        key: "watermark.opacity_percent",
        reason: "1〜100の範囲で指定してください。".into(),
    }]);
    assert_eq!(
        to_value(settings).unwrap(),
        json!({
            "code": "INVALID_SETTINGS", "code_number": 1, "message": "設定が正しくありません。",
            "fields": [{"key": "watermark.opacity_percent", "reason": "1〜100の範囲で指定してください。"}]
        })
    );
    let missing = Error::with_detail(ErrorCode::InputNotFound, "in.pdf");
    assert_eq!(
        to_value(missing).unwrap(),
        json!({
            "code": "INPUT_NOT_FOUND", "code_number": 10,
            "message": "入力ファイルが見つかりません。", "detail": "in.pdf"
        })
    );
    for code in [
        ErrorCode::InvalidSettings,
        ErrorCode::InputEncrypted,
        ErrorCode::OutputSameAsInput,
        ErrorCode::InternalError,
    ] {
        let value = to_value(Error::with_detail(code, "unused detail")).unwrap();
        assert!(value.get("detail").is_none());
    }
}

#[test]
fn json_diagnostics_include_position_and_category_only() {
    let input = "{\"not_a_known_field\": \"value\"}";
    let error = crate::settings::ProcessRequest::from_json(input).unwrap_err();
    let value = to_value(error).unwrap();
    assert_eq!(value["code"], "INVALID_REQUEST");
    let detail = value["detail"].as_str().unwrap();
    assert!(detail.starts_with("1行"));
    assert!(detail.ends_with("項目または型の誤り"));
    assert!(!detail.contains("not_a_known_field"));
    assert!(!detail.contains("value"));
}

#[test]
fn repaired_warning_joins_at_most_twenty_details() {
    let warning = Warning::input_repaired([]);
    assert_eq!(
        to_value(warning).unwrap(),
        json!({
            "code": "INPUT_REPAIRED", "message": "入力PDFに構造上の問題があったため、修復して処理しました。"
        })
    );
    let warning = Warning::input_repaired((0..=20).map(|i| format!("Warning {i}")));
    let value = to_value(warning).unwrap();
    let detail = value["detail"].as_str().unwrap();
    assert_eq!(detail.lines().count(), 20);
    assert!(detail.starts_with("Warning 0\n"));
    assert!(detail.ends_with("\nWarning 19"));
    assert!(value.get("code_number").is_none());
}

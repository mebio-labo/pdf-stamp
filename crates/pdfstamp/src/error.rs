#![forbid(unsafe_code)]

use serde::Serialize;
use serde_json::error::Category;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[repr(i32)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub(crate) enum ErrorCode {
    InvalidSettings = 1,
    InvalidRequest = 2,
    InputNotFound = 10,
    InputReadFailed = 11,
    InputNotPdf = 12,
    InputEncrypted = 13,
    InputSigned = 14,
    InputUnsupported = 15,
    FontNotFound = 20,
    FontNotEmbeddable = 21,
    FontUnsupported = 22,
    FontMissingGlyphs = 23,
    OutputSameAsInput = 30,
    OutputIdentityUnverifiable = 31,
    OutputExists = 32,
    OutputInvalidPath = 33,
    OutputWriteFailed = 34,
    OutputFsUnsupported = 35,
    PdfProcessingFailed = 40,
    OutputVerificationFailed = 41,
    OutOfMemory = 42,
    InternalError = 90,
}

impl ErrorCode {
    fn message(self) -> &'static str {
        match self {
            Self::InvalidSettings => "設定が正しくありません。",
            Self::InvalidRequest => "要求の形式が正しくありません。",
            Self::InputNotFound => "入力ファイルが見つかりません。",
            Self::InputReadFailed => "入力ファイルを読み込めません。",
            Self::InputNotPdf => "入力ファイルをPDFとして読み込めません。",
            Self::InputEncrypted => "暗号化または権限制限されたPDFは処理できません。",
            Self::InputSigned => "電子署名付きのPDFは処理できません。",
            Self::InputUnsupported => "このPDFの構造には対応していません。",
            Self::FontNotFound => "指定したフォントが見つかりません。",
            Self::FontNotEmbeddable => {
                "指定したフォントは、埋め込みまたはサブセット化が許可されていません。"
            }
            Self::FontUnsupported => "指定したフォントの形式には対応していません。",
            Self::FontMissingGlyphs => "指定したフォントに含まれない文字があります。",
            Self::OutputSameAsInput => {
                "出力先が入力ファイルと同じです。入力ファイルへの上書きはできません。"
            }
            Self::OutputIdentityUnverifiable => {
                "出力先が入力ファイルと同じかどうかを確認できないため、処理を中止しました。"
            }
            Self::OutputExists => "出力先にファイルが既に存在します。",
            Self::OutputInvalidPath => "出力先のパスが正しくありません。",
            Self::OutputWriteFailed => "出力ファイルを書き込めません。",
            Self::OutputFsUnsupported => {
                "出力先のファイルシステムでは安全に書き込めないため、処理を中止しました。"
            }
            Self::PdfProcessingFailed => "PDFの処理中にエラーが発生しました。",
            Self::OutputVerificationFailed => "出力PDFの検証に失敗したため、出力を中止しました。",
            Self::OutOfMemory => "メモリが不足しているため、処理できませんでした。",
            Self::InternalError => "内部エラーが発生しました。",
        }
    }
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct FieldError {
    pub(crate) key: &'static str,
    pub(crate) reason: String,
}

#[derive(Debug, Serialize, thiserror::Error)]
#[error("{message}")]
pub(crate) struct Error {
    code: ErrorCode,
    code_number: i32,
    message: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    detail: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    fields: Option<Vec<FieldError>>,
}

impl Error {
    pub(crate) fn new(code: ErrorCode) -> Self {
        Self {
            code,
            code_number: code as i32,
            message: code.message(),
            detail: None,
            fields: (code == ErrorCode::InvalidSettings).then(Vec::new),
        }
    }

    pub(crate) fn with_detail(code: ErrorCode, detail: impl Into<String>) -> Self {
        let mut error = Self::new(code);
        if !matches!(
            code,
            ErrorCode::InvalidSettings
                | ErrorCode::InputEncrypted
                | ErrorCode::OutputSameAsInput
                | ErrorCode::InternalError
        ) {
            error.detail = Some(detail.into());
        }
        error
    }

    pub(crate) fn invalid_settings(fields: Vec<FieldError>) -> Self {
        Self {
            fields: Some(fields),
            ..Self::new(ErrorCode::InvalidSettings)
        }
    }

    pub(crate) fn from_json(error: serde_json::Error) -> Self {
        let category = match error.classify() {
            Category::Io => "読み込みエラー",
            Category::Syntax => "構文の誤り",
            Category::Data => "項目または型の誤り",
            Category::Eof => "入力が途中で終了しました",
        };
        let detail = format!("{}行{}列: {category}", error.line(), error.column());
        Self::with_detail(ErrorCode::InvalidRequest, detail)
    }

    #[cfg(test)]
    pub(crate) fn code(&self) -> ErrorCode {
        self.code
    }

    pub(crate) fn code_number(&self) -> i32 {
        self.code_number
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
enum WarningCode {
    InputRepaired,
}

#[derive(Debug, Serialize)]
pub(crate) struct Warning {
    code: WarningCode,
    message: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    detail: Option<String>,
}

impl Warning {
    pub(crate) fn input_repaired(warnings: impl IntoIterator<Item = String>) -> Self {
        let warnings: Vec<_> = warnings.into_iter().take(20).collect();
        Self {
            code: WarningCode::InputRepaired,
            message: "入力PDFに構造上の問題があったため、修復して処理しました。",
            detail: (!warnings.is_empty()).then(|| warnings.join("\n")),
        }
    }
}

#[cfg(test)]
mod tests;

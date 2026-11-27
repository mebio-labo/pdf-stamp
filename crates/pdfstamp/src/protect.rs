#![forbid(unsafe_code)]

use std::ffi::{CStr, CString};

use crate::error::{Error, ErrorCode};
use crate::qpdf::{Document, Failure, Kind, Permissions, R6};

pub(crate) fn encryption(owner: &CStr) -> R6<'_> {
    R6 {
        user: c"",
        owner,
        accessibility: true,
        permissions: Permissions {
            print_high_res: true,
            extract: true,
            assemble: false,
            annotate: false,
            fill_forms: false,
            modify_other: false,
        },
        encrypt_metadata: true,
    }
}

pub(crate) fn write(
    document: &Document<'_>,
    owner_password: &str,
    pages: usize,
) -> Result<Vec<u8>, Error> {
    let owner = CString::new(owner_password)
        .map_err(|_| Failure::new("権限パスワードを qpdf に渡せません。"))?;
    let bytes = document.write_r6(encryption(&owner))?;
    verify(&bytes, pages)?;
    Ok(bytes)
}

fn verify(bytes: &[u8], expected_pages: usize) -> Result<(), Error> {
    let verification_error = |failure: Failure| {
        Error::with_detail(ErrorCode::OutputVerificationFailed, failure.to_string())
    };
    let document =
        Document::read(bytes, c"出力PDF").map_err(|error| verification_error(error.failure))?;
    check_output(&document, expected_pages).map_err(verification_error)
}

fn check_output(document: &Document<'_>, expected_pages: usize) -> Result<(), Failure> {
    require(document.encrypted()?, "暗号化")?;
    let encrypt = document.trailer()?.key(c"/Encrypt")?;
    require(encrypt.kind()? == Kind::Dictionary, "/Encrypt 辞書")?;
    require(encrypt.key(c"/V")?.integer()? == Some(5), "/Encrypt /V 5")?;
    require(encrypt.key(c"/R")?.integer()? == Some(6), "/Encrypt /R 6")?;

    let permissions = document.protection_permissions()?;
    require(permissions.print_high_res, "高解像度の印刷の許可")?;
    require(permissions.extract, "内容のコピーの許可")?;
    require(!permissions.assemble, "文書アセンブリの制限")?;
    require(!permissions.annotate, "注釈の制限")?;
    require(!permissions.fill_forms, "フォーム入力の制限")?;
    require(!permissions.modify_other, "その他の編集の制限")?;
    require(document.page_count()? == expected_pages, "ページ数の一致")
}

fn require(satisfied: bool, criterion: &str) -> Result<(), Failure> {
    if !satisfied {
        return Err(Failure::new(format!(
            "確認項目を満たしていません。{criterion}"
        )));
    }
    Ok(())
}

#[cfg(test)]
#[path = "protect_tests.rs"]
mod tests;

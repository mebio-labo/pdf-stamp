use std::ffi::{CStr, CString, c_char};
use std::panic::{self, AssertUnwindSafe, UnwindSafe};
use std::ptr;

use serde::Serialize;

use crate::error::{Error, ErrorCode, Warning};
use crate::fonts::FontInfo;
use crate::pipeline;
use crate::settings::{Defaults, Limits, ProcessRequest};

const ABI_VERSION: u32 = 1;
static LIBRARY_VERSION: &str = concat!(env!("CARGO_PKG_VERSION"), "\0");

/// ABI の版を返します。現在は 1 です。どのスレッドからでも呼び出せます。
#[unsafe(no_mangle)]
pub(crate) extern "C" fn pdfstamp_abi_version() -> u32 {
    ABI_VERSION
}

/// ライブラリの版を NUL 終端の UTF-8 で返します。静的な文字列であり、
/// ライブラリをアンロードするまで有効です。変更や解放はできません。
/// どのスレッドからでも呼び出せます。
#[unsafe(no_mangle)]
pub(crate) extern "C" fn pdfstamp_library_version() -> *const c_char {
    LIBRARY_VERSION.as_ptr().cast()
}

/// 既定値と設定範囲を UTF-8 の JSON で返します。どのスレッドからでも呼び出せます。
///
/// out_json は書き込み可能な char * の領域を指す必要があります。NULL を渡すと
/// INVALID_REQUEST を返します。呼び出し時に *out_json を NULL に初期化します。
/// JSON を用意できた場合は NUL 終端の文字列を設定します。文字列の所有権は
/// 呼び出し側に移り、pdfstamp_free_string で 1 回だけ解放してください。
/// 戻り値が処理結果を示します。成功は 0 で、失敗はエラー番号です。
#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn pdfstamp_get_defaults(out_json: *mut *mut c_char) -> i32 {
    // SAFETY: The caller supplies a writable slot or NULL.
    unsafe {
        respond(out_json, Success::Query, || {
            let (defaults, limits) = pipeline::defaults();
            Ok(DefaultsResponse {
                ok: true,
                defaults,
                limits,
                warnings: [],
            })
        })
    }
}

/// 使用候補のフォント一覧を UTF-8 の JSON で返します。どのスレッドからでも呼び出せます。
///
/// out_json は書き込み可能な char * の領域を指す必要があります。NULL を渡すと
/// INVALID_REQUEST を返します。呼び出し時に *out_json を NULL に初期化します。
/// JSON を用意できた場合は NUL 終端の文字列を設定します。文字列の所有権は
/// 呼び出し側に移り、pdfstamp_free_string で 1 回だけ解放してください。
/// 戻り値が処理結果を示します。成功は 0 で、失敗はエラー番号です。
#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn pdfstamp_list_fonts(out_json: *mut *mut c_char) -> i32 {
    // SAFETY: The caller supplies a writable slot or NULL.
    unsafe {
        respond(out_json, Success::Query, || {
            Ok(FontsResponse {
                ok: true,
                fonts: pipeline::list_fonts(),
                warnings: [],
            })
        })
    }
}

/// PDF に透かしを付け、保護して保存します。どのスレッドからでも呼び出せます。
/// request_json は NUL 終端の UTF-8 の JSON 文字列です。文字列は呼び出しの間
/// 読み取り可能である必要があり、ライブラリは保持しません。NULL の場合は
/// INVALID_REQUEST を返します。
///
/// out_json は書き込み可能な char * の領域を指す必要があります。NULL を渡すと
/// INVALID_REQUEST を返します。呼び出し時に *out_json を NULL に初期化します。
/// JSON を用意できた場合は NUL 終端の文字列を設定します。文字列の所有権は
/// 呼び出し側に移り、pdfstamp_free_string で 1 回だけ解放してください。
/// 戻り値が処理結果を示します。出力を確定した場合は、JSON の有無にかかわらず
/// 0 を返します。処理が失敗した場合はエラー番号を返します。
#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn pdfstamp_process(
    request_json: *const c_char,
    out_json: *mut *mut c_char,
) -> i32 {
    // SAFETY: The caller supplies a writable slot or NULL and a readable C string or NULL.
    unsafe {
        respond(out_json, Success::FileCommitted, || {
            if request_json.is_null() {
                return Err(Error::with_detail(
                    ErrorCode::InvalidRequest,
                    "request_json が NULL です。",
                ));
            }
            let request = CStr::from_ptr(request_json).to_str().map_err(|_| {
                Error::with_detail(ErrorCode::InvalidRequest, "要求が UTF-8 ではありません。")
            })?;
            let result = pipeline::process(ProcessRequest::from_json(request)?)?;
            Ok(ProcessResponse {
                ok: true,
                page_count: result.page_count,
                warnings: result.warnings,
            })
        })
    }
}

/// このライブラリから out_json で受け取った文字列を解放します。NULL も渡せます。
/// 受け取った文字列は変更せず、1 回だけこの関数に渡してください。
/// どのスレッドからでも呼び出せます。
#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn pdfstamp_free_string(s: *mut c_char) {
    let _ = guarded(|| {
        if !s.is_null() {
            // SAFETY: The caller transfers a live unmodified CString from this library.
            drop(unsafe { CString::from_raw(s) });
        }
    });
}

#[derive(Serialize)]
struct DefaultsResponse {
    ok: bool,
    #[serde(flatten)]
    defaults: Defaults,
    limits: Limits,
    warnings: [Warning; 0],
}

#[derive(Serialize)]
struct FontsResponse {
    ok: bool,
    fonts: Vec<FontInfo>,
    warnings: [Warning; 0],
}

#[derive(Serialize)]
struct ProcessResponse {
    ok: bool,
    page_count: usize,
    warnings: Vec<Warning>,
}

#[derive(Serialize)]
struct ErrorResponse<'a> {
    ok: bool,
    error: &'a Error,
    warnings: [Warning; 0],
}

enum Success {
    Query,
    FileCommitted,
}

/// The output slot must be writable when non-null.
unsafe fn respond<T: Serialize + UnwindSafe>(
    out_json: *mut *mut c_char,
    success: Success,
    run: impl FnOnce() -> Result<T, Error> + UnwindSafe,
) -> i32 {
    if out_json.is_null() {
        return ErrorCode::InvalidRequest as i32;
    }
    // SAFETY: The non-null slot is writable for the duration of the call.
    unsafe { out_json.write(ptr::null_mut()) };

    let (code, json) = match guarded(run) {
        Ok(Ok(result)) => match guarded(move || encode(&result)) {
            Ok(json) => (0, json),
            Err(()) if matches!(success, Success::FileCommitted) => (0, None),
            Err(()) => internal_error(),
        },
        Ok(Err(error)) => match guarded(|| encode_error(&error)) {
            Ok(json) => (error.code_number(), json),
            Err(()) => internal_error(),
        },
        Err(()) => internal_error(),
    };
    if let Some(json) = json {
        // SAFETY: The caller's slot is still writable and now receives ownership of the string.
        unsafe { out_json.write(json.into_raw()) };
    }
    code
}

fn encode(value: &impl Serialize) -> Option<CString> {
    CString::new(serde_json::to_vec(value).ok()?).ok()
}

fn encode_error(error: &Error) -> Option<CString> {
    encode(&ErrorResponse {
        ok: false,
        error,
        warnings: [],
    })
}

fn internal_error() -> (i32, Option<CString>) {
    let code = ErrorCode::InternalError;
    let json = guarded(|| encode_error(&Error::new(code))).ok().flatten();
    (code as i32, json)
}

fn guarded<T>(run: impl FnOnce() -> T + UnwindSafe) -> Result<T, ()> {
    match panic::catch_unwind(run) {
        Ok(result) => Ok(result),
        Err(payload) => {
            // A custom panic payload can also panic during destruction.
            if let Err(second) = panic::catch_unwind(AssertUnwindSafe(|| drop(payload))) {
                std::mem::forget(second);
            }
            Err(())
        }
    }
}

#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};
use std::{fs, ptr};

use serde::{Serialize, Serializer};
use serde_json::{Value, json};

use super::*;

unsafe fn take_json(raw: *mut c_char) -> Value {
    assert!(!raw.is_null());
    // SAFETY: This pointer was returned by the API and has not been released.
    let value = serde_json::from_slice(unsafe { CStr::from_ptr(raw) }.to_bytes());
    // SAFETY: JSON has been copied into the Value, and ownership is still with this caller.
    unsafe { pdfstamp_free_string(raw) };
    value.unwrap()
}

fn invoke_process(request: Option<&CStr>) -> (i32, Value) {
    let request = request.map_or(ptr::null(), CStr::as_ptr);
    let mut out = ptr::dangling_mut();
    // SAFETY: The request is either NULL or a live C string, and out is a writable slot.
    let code = unsafe { pdfstamp_process(request, &mut out) };
    // SAFETY: The API returned an owned response, which is consumed here.
    (code, unsafe { take_json(out) })
}

#[test]
fn versions_are_stable_and_return_a_borrowed_c_string() {
    assert_eq!(pdfstamp_abi_version(), 1);
    let version = pdfstamp_library_version();
    assert_eq!(version, pdfstamp_library_version());
    // SAFETY: The API returns a static NUL-terminated string.
    assert_eq!(
        unsafe { CStr::from_ptr(version) }.to_str(),
        Ok(env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn defaults_expose_the_documented_json_shape() {
    let mut out = ptr::dangling_mut();
    // SAFETY: out is a writable slot and the API transfers ownership of its response.
    let (code, result) = unsafe {
        let code = pdfstamp_get_defaults(&mut out);
        (code, take_json(out))
    };
    assert_eq!(code, 0);
    assert_eq!(
        result,
        json!({
            "ok": true,
            "watermark": {
                "size": { "percent": 100 }, "color": "#000000", "opacity_percent": 3,
                "rotation_deg": 55.0, "position": "center", "offset_x_mm": 0.0, "offset_y_mm": 0.0
            },
            "size_pt_initial": 60.0,
            "limits": {
                "text_max_chars": 200,
                "size_percent": { "min": 1, "max": 100 },
                "size_pt": { "min": 1.0, "max": 500.0 },
                "opacity_percent": { "min": 1, "max": 100 },
                "rotation_deg": { "min": -180.0, "max": 180.0 },
                "offset_mm": { "min": -500.0, "max": 500.0 },
                "owner_password_max_chars": 127
            },
            "warnings": []
        })
    );
}

#[test]
fn null_slots_are_rejected_and_null_strings_can_be_freed() {
    // SAFETY: The API explicitly accepts NULL for these arguments.
    unsafe {
        assert_eq!(
            pdfstamp_get_defaults(ptr::null_mut()),
            ErrorCode::InvalidRequest as i32
        );
        assert_eq!(
            pdfstamp_list_fonts(ptr::null_mut()),
            ErrorCode::InvalidRequest as i32
        );
        assert_eq!(
            pdfstamp_process(c"{}".as_ptr(), ptr::null_mut()),
            ErrorCode::InvalidRequest as i32
        );
        pdfstamp_free_string(ptr::null_mut());
    }
}

#[test]
fn distinguishes_invalid_requests_from_invalid_settings() {
    for request in [None, Some(c"\xff"), Some(c"{"), Some(c"[]"), Some(c"{}")] {
        let (code, result) = invoke_process(request);
        assert_eq!(code, ErrorCode::InvalidRequest as i32);
        assert_eq!(result["ok"], false);
        assert_eq!(result["error"]["code"], "INVALID_REQUEST");
        assert_eq!(result["error"]["code_number"], code);
        assert!(result["error"].get("fields").is_none());
        assert_eq!(result["warnings"], json!([]));
    }
    let request = c"{\"input_path\":\"\",\"output_path\":\"out.pdf\",\"watermark\":{\"text\":\"透かし\",\"font_postscript_name\":\"fixture\"},\"protection\":{\"owner_password\":\"fixture\"}}";
    let (code, result) = invoke_process(Some(request));
    assert_eq!(code, ErrorCode::InvalidSettings as i32);
    assert_eq!(result["error"]["code"], "INVALID_SETTINGS");
    assert_eq!(result["error"]["fields"][0]["key"], "input_path");
    assert!(result["error"].get("detail").is_none());
}

#[test]
fn clears_output_before_running_and_skips_the_operation_for_a_null_slot() {
    let mut out = ptr::dangling_mut();
    let slot = &raw mut out;
    // SAFETY: The raw slot remains live and is not accessed concurrently.
    let code = unsafe {
        respond(slot, Success::Query, || {
            assert!((*slot).is_null());
            Ok(true)
        })
    };
    assert_eq!(code, 0);
    // SAFETY: Counts as the single consumption of the returned string.
    assert_eq!(unsafe { take_json(out) }, true);
    // SAFETY: NULL is accepted and must prevent the closure from running.
    let code = unsafe { respond::<bool>(ptr::null_mut(), Success::Query, || unreachable!()) };
    assert_eq!(code, ErrorCode::InvalidRequest as i32);
}

#[test]
fn catches_an_operation_panic_and_returns_internal_error() {
    let mut out = ptr::dangling_mut();
    // SAFETY: out is a writable slot and the response is consumed once.
    let (code, value) = unsafe {
        let code = respond::<bool>(&mut out, Success::Query, || panic!("fixture panic"));
        (code, take_json(out))
    };
    assert_eq!(code, ErrorCode::InternalError as i32);
    assert_eq!(value["error"]["code"], "INTERNAL_ERROR");
    assert!(value["error"].get("detail").is_none());
    assert!(value["error"].get("fields").is_none());
}

struct BrokenResponse;

impl Serialize for BrokenResponse {
    fn serialize<S: Serializer>(&self, _: S) -> Result<S::Ok, S::Error> {
        Err(serde::ser::Error::custom("cannot encode test response"))
    }
}

struct PanickingResponse;

impl Serialize for PanickingResponse {
    fn serialize<S: Serializer>(&self, _: S) -> Result<S::Ok, S::Error> {
        panic!("fixture response serialization panic")
    }
}

#[test]
fn missing_result_json_preserves_success_when_the_operation_succeeded() {
    let mut out = ptr::dangling_mut();
    // SAFETY: out is a writable slot. The deliberately broken serializer produces no pointer.
    let code = unsafe { respond(&mut out, Success::Query, || Ok(BrokenResponse)) };
    assert_eq!(code, 0);
    assert!(out.is_null());
    out = ptr::dangling_mut();
    // SAFETY: out is a writable slot. A post-commit panic must not change the result.
    let code = unsafe { respond(&mut out, Success::FileCommitted, || Ok(PanickingResponse)) };
    assert_eq!(code, 0);
    assert!(out.is_null());
}

#[cfg(feature = "test-hooks")]
#[test]
fn processes_files_and_lists_fonts_through_the_public_abi() {
    let directory = tempfile::tempdir().unwrap();
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "api::tests::call_fixture_api",
            "--ignored",
            "--nocapture",
        ])
        .env("PDFSTAMP_TEST_FONT_DIR", crate::test_fonts::DIRECTORY)
        .env("PDFSTAMP_API_TEST_DIR", directory.path())
        .status()
        .unwrap();
    assert!(status.success());
}

#[cfg(feature = "test-hooks")]
#[test]
#[ignore = "launched in a child process with a fixture-only font source"]
fn call_fixture_api() {
    let dir = PathBuf::from(std::env::var_os("PDFSTAMP_API_TEST_DIR").unwrap());
    let input = dir.join("入力.pdf");
    let output = dir.join("出力.pdf");
    let original =
        crate::pdf_test_support::break_xref(crate::watermark_pdf::blank_pdf(&[(100.0, 150.0)]));
    fs::write(&input, &original).unwrap();

    let mut out = ptr::dangling_mut();
    // SAFETY: out is writable, and the returned string is consumed once.
    let (code, fonts) = unsafe {
        let code = pdfstamp_list_fonts(&mut out);
        (code, take_json(out))
    };
    assert_eq!(code, 0);
    assert_eq!(fonts["ok"], true);
    assert_eq!(fonts["warnings"], json!([]));
    let fonts = fonts["fonts"].as_array().unwrap();
    assert_eq!(fonts.len(), 1);
    assert_eq!(
        fonts[0]["postscript_name"],
        crate::test_fonts::POSTSCRIPT_NAME
    );
    assert_eq!(fonts[0]["embeddable"], true);

    let request = CString::new(json!({
        "input_path": input,
        "output_path": output,
        "watermark": { "text": "透かし123", "font_postscript_name": crate::test_fonts::POSTSCRIPT_NAME },
        "protection": { "owner_password": "fixture owner" }
    }).to_string()).unwrap();
    crate::file_io::test_hooks::install(crate::file_io::test_hooks::Stage::AfterCheck, || {
        panic!("fixture pipeline panic")
    });
    let (code, error) = invoke_process(Some(&request));
    assert_eq!(code, ErrorCode::InternalError as i32);
    assert_eq!(error["error"]["code"], "INTERNAL_ERROR");
    assert!(!output.exists());

    let (code, result) = invoke_process(Some(&request));
    assert_eq!(code, 0);
    assert_eq!(result["ok"], true);
    assert_eq!(result["page_count"], 1);
    assert_eq!(result["warnings"][0]["code"], "INPUT_REPAIRED");
    assert_eq!(fs::read(input).unwrap(), original);
    let bytes = fs::read(output).unwrap();
    assert!(
        crate::qpdf::Document::read(&bytes, c"ffi smoke")
            .unwrap()
            .encrypted()
            .unwrap()
    );
}

fn header_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("include/pdfstamp.h")
}

fn generate_header() -> cbindgen::Bindings {
    let crate_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let config = cbindgen::Config::from_file(crate_dir.join("cbindgen.toml")).unwrap();
    cbindgen::Builder::new()
        .with_config(config)
        .with_src(crate_dir.join("src/api.rs"))
        .generate()
        .unwrap()
}

#[test]
fn committed_header_matches_generated_header() {
    let mut generated = Vec::new();
    generate_header().write(&mut generated);
    let committed = fs::read_to_string(header_path()).unwrap_or_default();
    assert_eq!(
        committed.replace("\r\n", "\n"),
        String::from_utf8(generated).unwrap(),
        "Regenerate with: cargo test -p pdfstamp regenerate_header -- --ignored"
    );
}

#[test]
#[ignore = "updates the public header on explicit request"]
fn regenerate_header() {
    generate_header().write_to_file(header_path());
}

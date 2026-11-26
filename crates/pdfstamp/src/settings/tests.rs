use serde_json::{Value, json, to_value};

use super::*;
use crate::error::ErrorCode;

fn minimum_request() -> Value {
    json!({
        "input_path": "in.pdf",
        "output_path": "out.pdf",
        "watermark": {"text": "社外秘", "font_postscript_name": "HiraginoSans-W6"},
        "protection": {"owner_password": "fixture"}
    })
}

fn parse_request(json: &str) -> Result<ProcessRequest<Position>, Error> {
    ProcessRequest::from_json(json)?.validate()
}

fn parse(value: &Value) -> Result<ProcessRequest<Position>, Error> {
    parse_request(&value.to_string())
}

fn assert_invalid_setting(result: Result<ProcessRequest<Position>, Error>, key: &str) {
    let error = result.unwrap_err();
    assert_eq!(error.code(), ErrorCode::InvalidSettings);
    let value = to_value(error).unwrap();
    let fields = value["fields"].as_array().unwrap();
    assert_eq!(fields.len(), 1, "{fields:?}");
    assert_eq!(fields[0]["key"], key);
    assert!(value.get("detail").is_none());
}

#[test]
fn omitted_options_match_defaults_and_advertised_limits() {
    let request = parse(&minimum_request()).unwrap();
    assert!(!request.overwrite);
    let defaults = to_value(defaults()).unwrap();
    assert_eq!(
        defaults,
        json!({
            "watermark": {
                "size": {"percent": 100}, "color": "#000000", "opacity_percent": 3,
                "rotation_deg": 55.0, "position": "center", "offset_x_mm": 0.0, "offset_y_mm": 0.0
            },
            "size_pt_initial": 60.0
        })
    );
    let watermark = to_value(request.watermark).unwrap();
    for (key, value) in defaults["watermark"].as_object().unwrap() {
        assert_eq!(&watermark[key], value, "{key}");
    }
    assert_eq!(
        to_value(limits()).unwrap(),
        json!({
            "text_max_chars": 200,
            "size_percent": {"min": 1, "max": 100},
            "size_pt": {"min": 1.0, "max": 500.0},
            "opacity_percent": {"min": 1, "max": 100},
            "rotation_deg": {"min": -180.0, "max": 180.0},
            "offset_mm": {"min": -500.0, "max": 500.0},
            "owner_password_max_chars": 127
        })
    );
}

#[test]
fn numeric_endpoints_are_inclusive() {
    let cases = [
        (
            "size",
            "size.percent",
            json!({"percent": 1}),
            json!({"percent": 100}),
            json!({"percent": 0}),
            json!({"percent": 101}),
        ),
        (
            "size",
            "size.pt",
            json!({"pt": 1.0}),
            json!({"pt": 500.0}),
            json!({"pt": 0.99}),
            json!({"pt": 500.01}),
        ),
        (
            "opacity_percent",
            "opacity_percent",
            json!(1),
            json!(100),
            json!(0),
            json!(300),
        ),
        (
            "rotation_deg",
            "rotation_deg",
            json!(-180),
            json!(180),
            json!(-180.01),
            json!(180.01),
        ),
        (
            "offset_x_mm",
            "offset_x_mm",
            json!(-500),
            json!(500),
            json!(-500.01),
            json!(500.01),
        ),
        (
            "offset_y_mm",
            "offset_y_mm",
            json!(-500),
            json!(500),
            json!(-500.01),
            json!(500.01),
        ),
    ];

    for (field, key, min, max, below, above) in cases {
        let mut request = minimum_request();
        for value in [min, max] {
            request["watermark"][field] = value;
            assert!(
                parse(&request).is_ok(),
                "{key}: {}",
                request["watermark"][field]
            );
        }
        for value in [below, above] {
            request["watermark"][field] = value;
            assert_invalid_setting(parse(&request), &format!("watermark.{key}"));
        }
    }
}

#[test]
fn text_counts_unicode_scalars_and_keeps_spaces() {
    let mut request = minimum_request();
    for text in [
        "秘".to_owned(),
        "秘".repeat(200),
        " \u{3000}秘\u{e0100} ".to_owned(),
    ] {
        request["watermark"]["text"] = json!(text);
        assert_eq!(parse(&request).unwrap().watermark.text, text);
    }
    for text in [
        "".to_owned(),
        "秘".repeat(201),
        "一\u{301}".repeat(101),
        " \u{3000}\u{a0}".into(),
    ] {
        request["watermark"]["text"] = json!(text);
        assert_invalid_setting(parse(&request), "watermark.text");
    }
    for separator in [
        '\0', '\n', '\t', '\u{007f}', '\u{0085}', '\u{2028}', '\u{2029}',
    ] {
        request["watermark"]["text"] = json!(format!("一{separator}二"));
        assert_invalid_setting(parse(&request), "watermark.text");
    }
}

#[test]
fn passwords_are_printable_ascii_and_preserve_spaces() {
    let mut request = minimum_request();
    for password in [" ".to_owned(), "~".repeat(127), " spaced ~ ".to_owned()] {
        request["protection"]["owner_password"] = json!(password);
        assert_eq!(parse(&request).unwrap().protection.owner_password, password);
    }
    for password in ["", &"x".repeat(128), "\u{7f}", "\t", "a\0b", "日本語", "é"] {
        request["protection"]["owner_password"] = json!(password);
        assert_invalid_setting(parse(&request), "protection.owner_password");
    }
}

#[test]
fn positions_and_color_use_the_documented_spellings() {
    let positions = [
        ("top_left", Position::TopLeft),
        ("top_center", Position::TopCenter),
        ("top_right", Position::TopRight),
        ("middle_left", Position::MiddleLeft),
        ("center", Position::Center),
        ("middle_right", Position::MiddleRight),
        ("bottom_left", Position::BottomLeft),
        ("bottom_center", Position::BottomCenter),
        ("bottom_right", Position::BottomRight),
    ];
    let mut request = minimum_request();
    request["watermark"]["color"] = json!("#aBcD09");
    for (name, position) in positions {
        request["watermark"]["position"] = json!(name);
        let validated = parse(&request).unwrap();
        assert_eq!(validated.watermark.position, position);
        assert_eq!(validated.watermark.color, "#aBcD09");
        assert_eq!(to_value(validated).unwrap()["watermark"]["position"], name);
    }
    for color in [
        "000000",
        "#123",
        "#1234567",
        "#01020g",
        "#１２３",
        " #123ABC",
    ] {
        request["watermark"]["color"] = json!(color);
        assert_invalid_setting(parse(&request), "watermark.color");
    }
    request["watermark"]["color"] = json!("#123ABC");
    for position in ["", "Center", "top-left", "bottom_middle"] {
        request["watermark"]["position"] = json!(position);
        assert_invalid_setting(parse(&request), "watermark.position");
    }
}

#[test]
fn reports_every_invalid_field() {
    let result = parse(&json!({
        "input_path": "", "output_path": "", "overwrite": true,
        "watermark": {
            "text": "\u{2029}", "font_postscript_name": "", "size": {"pt": 0},
            "color": "invalid", "opacity_percent": 300, "rotation_deg": -200,
            "position": "somewhere", "offset_x_mm": 1000, "offset_y_mm": -1000
        },
        "protection": {"owner_password": "パスワード"}
    }));
    let error = to_value(result.unwrap_err()).unwrap();
    let keys: Vec<_> = error["fields"]
        .as_array()
        .unwrap()
        .iter()
        .map(|field| field["key"].as_str().unwrap())
        .collect();
    assert_eq!(
        keys,
        [
            "input_path",
            "output_path",
            "watermark.text",
            "watermark.font_postscript_name",
            "watermark.size.pt",
            "watermark.color",
            "watermark.opacity_percent",
            "watermark.rotation_deg",
            "watermark.position",
            "watermark.offset_x_mm",
            "watermark.offset_y_mm",
            "protection.owner_password",
        ]
    );
}

#[test]
fn invalid_json_shape_is_a_request_error() {
    let base = minimum_request();
    let mutations = [
        ("/extra", json!(1)),
        ("/overwrite", Value::Null),
        ("/overwrite", json!(0)),
        ("/input_path", Value::Null),
        ("/watermark", json!(["text", "font"])),
        ("/watermark/extra", json!(0)),
        ("/watermark/text", json!(3)),
        ("/watermark/size", json!({"pt": 1, "percent": 100})),
        ("/watermark/size", json!({})),
        ("/watermark/size", json!("percent")),
        ("/watermark/size", json!({"percent": 100.0})),
        ("/watermark/size", json!({"em": 1})),
        ("/watermark/size", json!({"pt": null})),
        ("/watermark/position", json!(0)),
        ("/watermark/opacity_percent", json!("3")),
        ("/watermark/opacity_percent", json!(3.0)),
        ("/protection", json!(["fixture"])),
        ("/protection/extra", json!(true)),
        ("/protection/owner_password", Value::Null),
    ];
    for (pointer, value) in mutations {
        let mut request = base.clone();
        let (parent, field) = pointer.rsplit_once('/').unwrap();
        request.pointer_mut(parent).unwrap()[field] = value;
        assert_eq!(
            parse(&request).unwrap_err().code(),
            ErrorCode::InvalidRequest,
            "{request}"
        );
    }
    for field in ["input_path", "output_path", "watermark", "protection"] {
        let mut request = base.clone();
        request.as_object_mut().unwrap().remove(field);
        assert_eq!(
            parse(&request).unwrap_err().code(),
            ErrorCode::InvalidRequest
        );
    }
    for field in [
        "size",
        "color",
        "opacity_percent",
        "rotation_deg",
        "position",
        "offset_x_mm",
        "offset_y_mm",
    ] {
        let mut request = base.clone();
        request["watermark"][field] = Value::Null;
        assert_eq!(
            parse(&request).unwrap_err().code(),
            ErrorCode::InvalidRequest,
            "{field}"
        );
    }
    let nested_missing = [
        ("watermark", "text"),
        ("watermark", "font_postscript_name"),
        ("protection", "owner_password"),
    ];
    for (parent, field) in nested_missing {
        let mut request = base.clone();
        request[parent].as_object_mut().unwrap().remove(field);
        assert_eq!(
            parse(&request).unwrap_err().code(),
            ErrorCode::InvalidRequest,
            "{field}"
        );
    }
    for malformed in [
        "null",
        "[\"in.pdf\", \"out.pdf\", false, [\"text\", \"font\"], [\"fixture\"]]",
        "{",
        &format!("{base} false"),
    ] {
        assert_eq!(
            parse_request(malformed).unwrap_err().code(),
            ErrorCode::InvalidRequest
        );
    }
}

#[test]
fn integers_are_checked_as_i64_before_checking_the_setting_range() {
    let base = minimum_request().to_string();
    let with_watermark_fields =
        |fields: &str| base.replacen("\"watermark\":{", &format!("\"watermark\":{{{fields},"), 1);
    for integer in ["9223372036854775807", "-9223372036854775808", "-0"] {
        let opacity = with_watermark_fields(&format!("\"opacity_percent\":{integer}"));
        assert_invalid_setting(parse_request(&opacity), "watermark.opacity_percent");
        let size = with_watermark_fields(&format!(r#""size":{{"percent":{integer}}}"#));
        assert_invalid_setting(parse_request(&size), "watermark.size.percent");
    }
    for token in ["9223372036854775808", "-9223372036854775809", "-0.0", "1e0"] {
        let opacity = with_watermark_fields(&format!("\"opacity_percent\":{token}"));
        assert_eq!(
            parse_request(&opacity).unwrap_err().code(),
            ErrorCode::InvalidRequest
        );
        let size = with_watermark_fields(&format!(r#""size":{{"percent":{token}}}"#));
        assert_eq!(
            parse_request(&size).unwrap_err().code(),
            ErrorCode::InvalidRequest
        );
    }
    let non_finite = with_watermark_fields(r#""rotation_deg":1e999"#);
    assert_eq!(
        parse_request(&non_finite).unwrap_err().code(),
        ErrorCode::InvalidRequest
    );
    let duplicate = with_watermark_fields(r#""text":"duplicate""#);
    assert_eq!(
        parse_request(&duplicate).unwrap_err().code(),
        ErrorCode::InvalidRequest
    );
}

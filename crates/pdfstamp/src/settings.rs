#![forbid(unsafe_code)]

use std::fmt;
use std::marker::PhantomData;

use serde::de::{Error as _, MapAccess, Visitor, value::MapAccessDeserializer};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::value::RawValue;

use crate::error::{Error, FieldError};
pub(crate) use crate::geometry::Position;

#[derive(Debug, Serialize, Deserialize)]
#[serde(
    deny_unknown_fields,
    bound(deserialize = "P: Deserialize<'de> + Default")
)]
pub(crate) struct ProcessRequest<P> {
    pub(crate) input_path: String,
    pub(crate) output_path: String,
    #[serde(default)]
    pub(crate) overwrite: bool,
    #[serde(deserialize_with = "deserialize_object")]
    pub(crate) watermark: WatermarkSettings<P>,
    #[serde(deserialize_with = "deserialize_object")]
    pub(crate) protection: ProtectionSettings,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct WatermarkSettings<P> {
    pub(crate) text: String,
    pub(crate) font_postscript_name: String,
    #[serde(default)]
    pub(crate) size: WatermarkSize,
    #[serde(default = "default_color")]
    pub(crate) color: String,
    #[serde(default = "default_opacity", deserialize_with = "deserialize_integer")]
    pub(crate) opacity_percent: i64,
    #[serde(default = "default_rotation")]
    pub(crate) rotation_deg: f64,
    #[serde(default)]
    pub(crate) position: P,
    #[serde(default = "default_offset_x")]
    pub(crate) offset_x_mm: f64,
    #[serde(default = "default_offset_y")]
    pub(crate) offset_y_mm: f64,
}

impl<P> WatermarkSettings<P> {
    pub(crate) fn rgb(&self) -> Option<[u8; 3]> {
        let hex = self.color.strip_prefix('#')?;
        if hex.len() != 6 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return None;
        }
        let [_, red, green, blue] = u32::from_str_radix(hex, 16).ok()?.to_be_bytes();
        Some([red, green, blue])
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ProtectionSettings {
    pub(crate) owner_password: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum WatermarkSize {
    Percent(#[serde(deserialize_with = "deserialize_integer")] i64),
    Pt(f64),
}

impl Default for WatermarkSize {
    fn default() -> Self {
        DEFAULT_WATERMARK.size
    }
}

impl Position {
    const ALL: [Self; 9] = [
        Self::TopLeft,
        Self::TopCenter,
        Self::TopRight,
        Self::MiddleLeft,
        Self::Center,
        Self::MiddleRight,
        Self::BottomLeft,
        Self::BottomCenter,
        Self::BottomRight,
    ];

    fn as_str(self) -> &'static str {
        match self {
            Self::TopLeft => "top_left",
            Self::TopCenter => "top_center",
            Self::TopRight => "top_right",
            Self::MiddleLeft => "middle_left",
            Self::Center => "center",
            Self::MiddleRight => "middle_right",
            Self::BottomLeft => "bottom_left",
            Self::BottomCenter => "bottom_center",
            Self::BottomRight => "bottom_right",
        }
    }
}

impl Serialize for Position {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

#[derive(Debug, Deserialize)]
#[serde(transparent)]
pub(crate) struct RequestedPosition(String);

impl Default for RequestedPosition {
    fn default() -> Self {
        Self(DEFAULT_WATERMARK.position.as_str().to_owned())
    }
}

#[derive(Clone, Copy, Serialize)]
pub(crate) struct Defaults {
    watermark: WatermarkDefaults,
    size_pt_initial: f64,
}

#[derive(Clone, Copy, Serialize)]
struct WatermarkDefaults {
    size: WatermarkSize,
    color: &'static str,
    opacity_percent: i64,
    rotation_deg: f64,
    position: Position,
    offset_x_mm: f64,
    offset_y_mm: f64,
}

const DEFAULT_WATERMARK: WatermarkDefaults = WatermarkDefaults {
    size: WatermarkSize::Percent(100),
    color: "#000000",
    opacity_percent: 3,
    rotation_deg: 55.0,
    position: Position::Center,
    offset_x_mm: 0.0,
    offset_y_mm: 0.0,
};

const SIZE_PT_INITIAL: f64 = 60.0;

pub(crate) const fn defaults() -> Defaults {
    Defaults {
        watermark: DEFAULT_WATERMARK,
        size_pt_initial: SIZE_PT_INITIAL,
    }
}

fn default_color() -> String {
    DEFAULT_WATERMARK.color.to_owned()
}
fn default_opacity() -> i64 {
    DEFAULT_WATERMARK.opacity_percent
}
fn default_rotation() -> f64 {
    DEFAULT_WATERMARK.rotation_deg
}
fn default_offset_x() -> f64 {
    DEFAULT_WATERMARK.offset_x_mm
}
fn default_offset_y() -> f64 {
    DEFAULT_WATERMARK.offset_y_mm
}

#[derive(Clone, Copy, Serialize)]
pub(crate) struct Limits {
    text_max_chars: usize,
    size_percent: Bounds<i64>,
    size_pt: Bounds<f64>,
    opacity_percent: Bounds<i64>,
    rotation_deg: Bounds<f64>,
    offset_mm: Bounds<f64>,
    owner_password_max_chars: usize,
}

#[derive(Clone, Copy, Serialize)]
struct Bounds<T> {
    min: T,
    max: T,
}

impl<T: Copy + PartialOrd + fmt::Display> Bounds<T> {
    fn validate(self, value: T, key: &'static str, errors: &mut Vec<FieldError>) {
        if !(self.min..=self.max).contains(&value) {
            errors.push(FieldError {
                key,
                reason: format!("{}〜{}の範囲で指定してください。", self.min, self.max),
            });
        }
    }
}

const LIMITS: Limits = Limits {
    text_max_chars: 200,
    size_percent: Bounds { min: 1, max: 100 },
    size_pt: Bounds {
        min: 1.0,
        max: 500.0,
    },
    opacity_percent: Bounds { min: 1, max: 100 },
    rotation_deg: Bounds {
        min: -180.0,
        max: 180.0,
    },
    offset_mm: Bounds {
        min: -500.0,
        max: 500.0,
    },
    owner_password_max_chars: 127,
};

pub(crate) const fn limits() -> Limits {
    LIMITS
}

fn deserialize_object<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    struct Object<T>(PhantomData<T>);

    impl<'de, T: Deserialize<'de>> Visitor<'de> for Object<T> {
        type Value = T;

        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("a JSON object")
        }

        fn visit_map<M: MapAccess<'de>>(self, map: M) -> Result<T, M::Error> {
            T::deserialize(MapAccessDeserializer::new(map))
        }
    }

    // Serde's struct visitor also accepts positional sequences.
    deserializer.deserialize_map(Object(PhantomData))
}

fn deserialize_integer<'de, D: Deserializer<'de>>(deserializer: D) -> Result<i64, D::Error> {
    // serde_json treats -0 as a float. Reading the token as i64 keeps it distinct
    // from -0.0 and leaves its range check to validation.
    let token = <&RawValue>::deserialize(deserializer)?;
    token
        .get()
        .parse()
        .map_err(|_| D::Error::custom("expected an integer within i64 range"))
}

impl ProcessRequest<RequestedPosition> {
    pub(crate) fn from_json(json: &str) -> Result<Self, Error> {
        let mut deserializer = serde_json::Deserializer::from_str(json);
        let request = deserialize_object(&mut deserializer).map_err(Error::from_json)?;
        deserializer.end().map_err(Error::from_json)?;
        Ok(request)
    }

    pub(crate) fn validate(self) -> Result<ProcessRequest<Position>, Error> {
        let mut errors = Vec::new();
        for (key, path) in [
            ("input_path", &self.input_path),
            ("output_path", &self.output_path),
        ] {
            if path.is_empty() {
                errors.push(FieldError {
                    key,
                    reason: "パスを指定してください。".into(),
                });
            }
        }
        let position = self.watermark.validate(&mut errors);
        let password = &self.protection.owner_password;
        let password_reason =
            if !(1..=LIMITS.owner_password_max_chars).contains(&password.chars().count()) {
                Some(format!(
                    "1〜{}文字で指定してください。",
                    LIMITS.owner_password_max_chars
                ))
            } else if !password.bytes().all(|byte| (0x20..=0x7e).contains(&byte)) {
                Some("ASCIIの印字可能文字で指定してください。".into())
            } else {
                None
            };
        if let Some(reason) = password_reason {
            errors.push(FieldError {
                key: "protection.owner_password",
                reason,
            });
        }
        let (Some(position), true) = (position, errors.is_empty()) else {
            return Err(Error::invalid_settings(errors));
        };
        let WatermarkSettings {
            text,
            font_postscript_name,
            size,
            color,
            opacity_percent,
            rotation_deg,
            offset_x_mm,
            offset_y_mm,
            position: _,
        } = self.watermark;

        Ok(ProcessRequest {
            input_path: self.input_path,
            output_path: self.output_path,
            overwrite: self.overwrite,
            watermark: WatermarkSettings {
                text,
                font_postscript_name,
                size,
                color,
                opacity_percent,
                rotation_deg,
                offset_x_mm,
                offset_y_mm,
                position,
            },
            protection: self.protection,
        })
    }
}

impl WatermarkSettings<RequestedPosition> {
    fn validate(&self, errors: &mut Vec<FieldError>) -> Option<Position> {
        if let Some(reason) = text_error(&self.text) {
            errors.push(FieldError {
                key: "watermark.text",
                reason,
            });
        }
        if self.font_postscript_name.is_empty() {
            errors.push(FieldError {
                key: "watermark.font_postscript_name",
                reason: "フォントを指定してください。".into(),
            });
        }
        match self.size {
            WatermarkSize::Percent(value) => {
                LIMITS
                    .size_percent
                    .validate(value, "watermark.size.percent", errors)
            }
            WatermarkSize::Pt(value) => LIMITS.size_pt.validate(value, "watermark.size.pt", errors),
        }
        if self.rgb().is_none() {
            errors.push(FieldError {
                key: "watermark.color",
                reason: "#RRGGBB形式で指定してください。".into(),
            });
        }
        LIMITS
            .opacity_percent
            .validate(self.opacity_percent, "watermark.opacity_percent", errors);
        LIMITS
            .rotation_deg
            .validate(self.rotation_deg, "watermark.rotation_deg", errors);
        let position = Position::ALL
            .into_iter()
            .find(|position| position.as_str() == self.position.0);
        if position.is_none() {
            errors.push(FieldError {
                key: "watermark.position",
                reason: "指定できる9種類の配置位置から選択してください。".into(),
            });
        }
        LIMITS
            .offset_mm
            .validate(self.offset_x_mm, "watermark.offset_x_mm", errors);
        LIMITS
            .offset_mm
            .validate(self.offset_y_mm, "watermark.offset_y_mm", errors);
        position
    }
}

fn text_error(text: &str) -> Option<String> {
    if !(1..=LIMITS.text_max_chars).contains(&text.chars().count()) {
        Some(format!(
            "1〜{}文字で指定してください。",
            LIMITS.text_max_chars
        ))
    } else if text
        .chars()
        .any(|character| character.is_control() || matches!(character, '\u{2028}' | '\u{2029}'))
    {
        Some("制御文字や行区切り、段落区切りを含めることはできません。".into())
    } else if text.chars().all(char::is_whitespace) {
        Some("空白文字以外の文字を含めてください。".into())
    } else {
        None
    }
}

#[cfg(test)]
mod tests;

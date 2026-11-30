#![forbid(unsafe_code)]

use serde::Serialize;

// The library uses these values for validation and defaults. The CLI can describe
// those same values in help even when the dynamic library is unavailable.
pub(crate) const DEFAULT_SIZE_PERCENT: i64 = 100;
pub(crate) const DEFAULT_COLOR: &str = "#000000";
pub(crate) const DEFAULT_OPACITY: i64 = 3;
pub(crate) const DEFAULT_ROTATION: f64 = 55.0;
pub(crate) const DEFAULT_POSITION: Position = Position::Center;
pub(crate) const DEFAULT_OFFSET_X: f64 = 0.0;
pub(crate) const DEFAULT_OFFSET_Y: f64 = 0.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Position {
    TopLeft,
    TopCenter,
    TopRight,
    MiddleLeft,
    Center,
    MiddleRight,
    BottomLeft,
    BottomCenter,
    BottomRight,
}

impl Position {
    pub(crate) const ALL: [Self; 9] = [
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

    pub(crate) fn as_str(self) -> &'static str {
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

#[derive(Clone, Copy, Serialize)]
pub(crate) struct Limits {
    pub(crate) text_max_chars: usize,
    pub(crate) size_percent: Bounds<i64>,
    pub(crate) size_pt: Bounds<f64>,
    pub(crate) opacity_percent: Bounds<i64>,
    pub(crate) rotation_deg: Bounds<f64>,
    pub(crate) offset_mm: Bounds<f64>,
    pub(crate) owner_password_max_chars: usize,
}

#[derive(Clone, Copy, Serialize)]
pub(crate) struct Bounds<T> {
    pub(crate) min: T,
    pub(crate) max: T,
}

pub(crate) const LIMITS: Limits = Limits {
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

#![forbid(unsafe_code)]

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

#[derive(Clone, Copy, Debug)]
pub(crate) struct DisplayPage {
    pub(crate) width: f64,
    pub(crate) height: f64,
    pub(crate) user_unit: f64,
}

impl DisplayPage {
    pub(crate) fn points_to_units(self, points: f64) -> f64 {
        points / self.user_unit
    }

    fn millimeters_to_units(self, millimeters: f64) -> f64 {
        self.points_to_units(millimeters * 72.0 / 25.4)
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct PageGeometry {
    pub(crate) display: DisplayPage,
    /// PDF matrix [a, b, c, d, e, f] from display space to page space.
    pub(crate) display_to_page: [f64; 6],
}

impl PageGeometry {
    /// Absent CropBox, Rotate and UserUnit use the PDF defaults.
    pub(crate) fn new(
        media_box: [f64; 4],
        crop_box: Option<[f64; 4]>,
        rotate: Option<i64>,
        user_unit: Option<f64>,
    ) -> Result<Self, &'static str> {
        let media = normalize_box(media_box).ok_or("MediaBox に有限でない座標があります。")?;
        let crop = match crop_box {
            Some(crop) => normalize_box(crop).ok_or("CropBox に有限でない座標があります。")?,
            None => media,
        };
        let x0 = media[0].max(crop[0]);
        let y0 = media[1].max(crop[1]);
        let x1 = media[2].min(crop[2]);
        let y1 = media[3].min(crop[3]);
        let width = x1 - x0;
        let height = y1 - y0;
        if width <= 0.0 || height <= 0.0 || !width.is_finite() || !height.is_finite() {
            return Err("MediaBox と CropBox の共通範囲に、有限で正の幅と高さが必要です。");
        }

        let user_unit = user_unit.unwrap_or(1.0);
        if !user_unit.is_finite() || user_unit <= 0.0 {
            return Err("UserUnit は有限で正の数値である必要があります。");
        }

        let (width, height, display_to_page) = match rotate.unwrap_or(0).rem_euclid(360) {
            0 => (width, height, [1.0, 0.0, 0.0, 1.0, x0, y0]),
            90 => (height, width, [0.0, 1.0, -1.0, 0.0, x1, y0]),
            180 => (width, height, [-1.0, 0.0, 0.0, -1.0, x1, y1]),
            270 => (height, width, [0.0, -1.0, 1.0, 0.0, x0, y1]),
            _ => return Err("Rotate は90の整数倍である必要があります。"),
        };

        Ok(Self {
            display: DisplayPage {
                width,
                height,
                user_unit,
            },
            display_to_page,
        })
    }
}

fn normalize_box([x0, y0, x1, y1]: [f64; 4]) -> Option<[f64; 4]> {
    [x0, y0, x1, y1]
        .into_iter()
        .all(f64::is_finite)
        .then(|| [x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1)])
}

pub(crate) struct RotatedInk {
    /// Unrotated ink center relative to the baseline origin, in em units.
    center: [f64; 2],
    width: f64,
    height: f64,
    sin: f64,
    cos: f64,
}

pub(crate) struct Placement {
    #[cfg(test)]
    pub(crate) bounds: [f64; 4],
    /// Transform for drawing at the baseline origin in y-down coordinates.
    pub(crate) draw_transform: [f64; 6],
}

impl RotatedInk {
    pub(crate) fn new([x_min, y_min, x_max, y_max]: [f64; 4], rotation_deg: f64) -> Self {
        let (sin, cos) = match rotation_deg {
            0.0 => (0.0, 1.0),
            90.0 => (1.0, 0.0),
            -90.0 => (-1.0, 0.0),
            -180.0 | 180.0 => (0.0, -1.0),
            angle => angle.to_radians().sin_cos(),
        };
        let width = x_max - x_min;
        let height = y_max - y_min;
        Self {
            center: [(x_min + x_max) / 2.0, (y_min + y_max) / 2.0],
            width: width * cos.abs() + height * sin.abs(),
            height: width * sin.abs() + height * cos.abs(),
            sin,
            cos,
        }
    }

    pub(crate) fn fitting_font_size(&self, display: DisplayPage, fraction: f64) -> f64 {
        // A zero width or height places no constraint along that axis.
        (display.width / self.width).min(display.height / self.height) * fraction
    }

    pub(crate) fn place(
        &self,
        display: DisplayPage,
        font_size: f64,
        position: Position,
        [offset_x_mm, offset_y_mm]: [f64; 2],
    ) -> Placement {
        let half_width = font_size * self.width / 2.0;
        let half_height = font_size * self.height / 2.0;
        use Position::*;
        let x = match position {
            TopLeft | MiddleLeft | BottomLeft => half_width,
            TopCenter | Center | BottomCenter => display.width / 2.0,
            TopRight | MiddleRight | BottomRight => display.width - half_width,
        } + display.millimeters_to_units(offset_x_mm);
        let y = match position {
            BottomLeft | BottomCenter | BottomRight => half_height,
            MiddleLeft | Center | MiddleRight => display.height / 2.0,
            TopLeft | TopCenter | TopRight => display.height - half_height,
        } + display.millimeters_to_units(offset_y_mm);

        let [mx, my] = self.center.map(|coordinate| coordinate * font_size);
        let (sin, cos) = (self.sin, self.cos);
        // In y-down space the ink center is (mx, -my) and the rotation is -theta.
        let draw_transform = [
            cos,
            -sin,
            sin,
            cos,
            x - cos * mx + sin * my,
            display.height - y + sin * mx + cos * my,
        ];
        Placement {
            #[cfg(test)]
            bounds: [
                x - half_width,
                y - half_height,
                x + half_width,
                y + half_height,
            ],
            draw_transform,
        }
    }
}

#[cfg(test)]
#[path = "geometry_tests.rs"]
mod tests;

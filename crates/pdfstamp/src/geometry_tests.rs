use super::{DisplayPage, PageGeometry, Position, RotatedInk};

fn close(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() < 1e-9,
        "expected {expected}, got {actual}"
    );
}

#[test]
fn normalizes_boxes_selects_intersection_and_maps_each_rotation() {
    let media = [213.0, 174.0, -20.0, -40.0];
    let crop = Some([-30.0, 83.0, 113.0, 5.0]);
    let cases = [
        (None, (133.0, 78.0), [1.0, 0.0, 0.0, 1.0, -20.0, 5.0]),
        (Some(450), (78.0, 133.0), [0.0, 1.0, -1.0, 0.0, 113.0, 5.0]),
        (
            Some(-180),
            (133.0, 78.0),
            [-1.0, 0.0, 0.0, -1.0, 113.0, 83.0],
        ),
        (Some(-90), (78.0, 133.0), [0.0, -1.0, 1.0, 0.0, -20.0, 83.0]),
    ];
    for (rotate, dimensions, matrix) in cases {
        let page = PageGeometry::new(media, crop, rotate, Some(2.0)).unwrap();
        assert_eq!((page.display.width, page.display.height), dimensions);
        assert_eq!(page.display.user_unit, 2.0);
        assert_eq!(page.display_to_page, matrix);
    }

    let page = PageGeometry::new(media, None, None, None).unwrap();
    assert_eq!((page.display.width, page.display.height), (233.0, 214.0));
    assert_eq!(page.display.user_unit, 1.0);
}

#[test]
fn rejects_disjoint_degenerate_or_nonfinite_boxes_and_invalid_rotation_and_user_unit() {
    let media = [0.0, 0.0, 100.0, 200.0];
    for crop in [
        [101.0, 0.0, 102.0, 1.0],
        [100.0, 0.0, 102.0, 1.0],
        [1.0, 1.0, 1.0, 3.0],
        [f64::NAN, 0.0, 100.0, 200.0],
    ] {
        assert!(PageGeometry::new(media, Some(crop), None, None).is_err());
    }
    assert!(PageGeometry::new([0.0; 4], None, None, None).is_err());
    assert!(PageGeometry::new([0.0, 0.0, f64::INFINITY, 200.0], None, None, None).is_err());
    assert!(PageGeometry::new(media, None, Some(-45), None).is_err());
    for user_unit in [0.0, -1.0, f64::INFINITY, f64::NAN] {
        assert!(PageGeometry::new(media, None, None, Some(user_unit)).is_err());
    }
}

#[test]
fn percent_fits_rotated_bounds_in_portrait_and_landscape() {
    for (width, height) in [(595.0, 842.0), (842.0, 595.0)] {
        let display = DisplayPage {
            width,
            height,
            user_unit: 1.0,
        };
        for angle in [0.0, 90.0, 55.0, -30.0] {
            let ink = RotatedInk::new([0.25, -0.5, 1.75, 0.25], angle);
            let size = ink.fitting_font_size(display, 1.0);
            let [left, bottom, right, top] =
                ink.place(display, size, Position::Center, [0.0; 2]).bounds;
            assert!(left >= -1e-9 && bottom >= -1e-9);
            assert!(right <= width + 1e-9 && top <= height + 1e-9);
            close(left.min(bottom), 0.0);
            close((width - right).min(height - top), 0.0);
            close(ink.fitting_font_size(display, 0.5), size / 2.0);
        }
    }
}

#[test]
fn zero_extent_on_one_axis_does_not_limit_font_size() {
    let display = DisplayPage {
        width: 200.0,
        height: 100.0,
        user_unit: 1.0,
    };
    let ink = RotatedInk::new([0.0, -0.5, 0.0, 0.5], 0.0);
    close(ink.fitting_font_size(display, 1.0), 100.0);
    let ink = RotatedInk::new([0.0, -0.5, 0.0, 0.5], 90.0);
    close(ink.fitting_font_size(display, 1.0), 200.0);
}

#[test]
fn anchors_each_position_then_applies_physical_offsets() {
    use Position::*;
    let display = DisplayPage {
        width: 200.0,
        height: 120.0,
        user_unit: 2.0,
    };
    let font_size = display.points_to_units(48.0);
    close(font_size, 24.0);
    let cases = [
        (BottomLeft, 0.0, 0.0),
        (BottomCenter, 0.5, 0.0),
        (BottomRight, 1.0, 0.0),
        (MiddleLeft, 0.0, 0.5),
        (Center, 0.5, 0.5),
        (MiddleRight, 1.0, 0.5),
        (TopLeft, 0.0, 1.0),
        (TopCenter, 0.5, 1.0),
        (TopRight, 1.0, 1.0),
    ];
    for (angle, width, height) in [(0.0, 48.0, 24.0), (90.0, 24.0, 48.0)] {
        let ink = RotatedInk::new([0.25, -0.25, 2.25, 0.75], angle);
        for (position, x, y) in cases {
            let [left, bottom, right, top] = ink
                .place(display, font_size, position, [25.4, -12.7])
                .bounds;
            let x_start = x * (display.width - width) + 36.0;
            let y_start = y * (display.height - height) - 18.0;
            close(left, x_start);
            close(bottom, y_start);
            close(right, x_start + width);
            close(top, y_start + height);
        }
    }
}

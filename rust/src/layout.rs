//! Pure screen-density and orientation calculations for the edge overlay.

/// Returns [panel_width_px, tab_height_px, portrait_edge_offset_px].
/// Values preserve Android's prior Float-to-Int truncation behavior.
pub fn overlay_metrics(screen_width: i32, screen_height: i32, density: f32) -> [i32; 3] {
    let density = if density.is_finite() { density.max(0.0) } else { 1.0 };
    let px = |dp: f32| (dp * density).trunc() as i32;
    [
        px(272.0),
        px(190.0),
        if screen_height > screen_width { px(10.0) } else { 0 },
    ]
}

/// Return the reduced positive screen ratio [width, height].
/// Invalid or unavailable dimensions return [0, 0].
pub fn reduced_aspect_ratio(screen_width: i32, screen_height: i32) -> [i32; 2] {
    if screen_width <= 0 || screen_height <= 0 {
        return [0, 0];
    }

    let mut a = screen_width as u32;
    let mut b = screen_height as u32;
    while b != 0 {
        let remainder = a % b;
        a = b;
        b = remainder;
    }
    let divisor = a.max(1);
    [
        (screen_width as u32 / divisor) as i32,
        (screen_height as u32 / divisor) as i32,
    ]
}

/// Compute the centered quick-app launch bounds using the existing Android proportions.
/// Returns [left, top, right, bottom], preserving positive integer division semantics.
pub fn quick_app_launch_bounds(screen_width: i32, screen_height: i32) -> [i32; 4] {
    if screen_width <= 0 || screen_height <= 0 {
        return [0, 0, 0, 0];
    }
    let width = screen_width as i64;
    let height = screen_height as i64;
    [
        (width / 4) as i32,
        (height / 6) as i32,
        (width * 3 / 4) as i32,
        (height * 5 / 6) as i32,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quick_app_bounds_preserve_existing_fractional_screen_geometry() {
        assert_eq!(quick_app_launch_bounds(1080, 2400), [270, 400, 810, 2000]);
        assert_eq!(quick_app_launch_bounds(101, 201), [25, 33, 75, 167]);
    }

    #[test]
    fn quick_app_bounds_reject_invalid_screen_dimensions() {
        assert_eq!(quick_app_launch_bounds(0, 2400), [0, 0, 0, 0]);
        assert_eq!(quick_app_launch_bounds(1080, -1), [0, 0, 0, 0]);
    }

    #[test]
    fn aspect_ratio_is_reduced_for_portrait_and_landscape() {
        assert_eq!(reduced_aspect_ratio(1080, 2340), [6, 13]);
        assert_eq!(reduced_aspect_ratio(1920, 1080), [16, 9]);
        assert_eq!(reduced_aspect_ratio(720, 1600), [9, 20]);
    }

    #[test]
    fn invalid_screen_dimensions_return_zero_ratio() {
        assert_eq!(reduced_aspect_ratio(0, 1080), [0, 0]);
        assert_eq!(reduced_aspect_ratio(1080, 0), [0, 0]);
        assert_eq!(reduced_aspect_ratio(-1, 1080), [0, 0]);
    }

    #[test]
    fn dimensions_scale_with_density_using_truncation() {
        assert_eq!(overlay_metrics(1080, 2340, 3.0), [816, 570, 30]);
        assert_eq!(overlay_metrics(480, 800, 1.5), [408, 285, 15]);
    }

    #[test]
    fn landscape_and_square_displays_have_no_portrait_offset() {
        assert_eq!(overlay_metrics(1920, 1080, 2.0), [544, 380, 0]);
        assert_eq!(overlay_metrics(800, 800, 2.0), [544, 380, 0]);
    }

    #[test]
    fn invalid_density_falls_back_to_a_safe_unit_density() {
        assert_eq!(overlay_metrics(400, 800, f32::NAN), [272, 190, 10]);
        assert_eq!(overlay_metrics(400, 800, -1.0), [0, 0, 0]);
    }
}

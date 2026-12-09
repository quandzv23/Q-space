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

#[cfg(test)]
mod tests {
    use super::*;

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

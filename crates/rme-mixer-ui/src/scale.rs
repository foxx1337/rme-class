//! One window scale for mixer controls. Pixel constants are the size at scale 1.

use gpui_kit::{px, Pixels, Size};

/// Default gpui rem size. Text scales with this value.
pub const BASE_REM_PX: f32 = 16.0;

/// Mixer window size that fits the title, Submix, and three strip rows.
pub const MIXER_DESIGN_WIDTH: f32 = 1600.0;
pub const MIXER_DESIGN_HEIGHT: f32 = 1320.0;

/// ui-test window size that keeps today's layout.
pub const UI_TEST_DESIGN_WIDTH: f32 = 1480.0;
pub const UI_TEST_DESIGN_HEIGHT: f32 = 760.0;

/// Scale from the current window size. The tighter axis wins, so scale 1
/// matches the design window and a smaller window shrinks the whole mixer.
pub fn window_scale(size: Size<Pixels>, design_width: f32, design_height: f32) -> f32 {
    let width = f32::from(size.width).max(1.0);
    let height = f32::from(size.height).max(1.0);
    (width / design_width).min(height / design_height)
}

/// Multiply a scale-1 pixel length by the window scale.
pub fn scaled(value: f32, scale: f32) -> Pixels {
    px(value * scale)
}

/// Multiply a scale-1 `Pixels` length by the window scale.
pub fn scaled_px(value: Pixels, scale: f32) -> Pixels {
    px(f32::from(value) * scale)
}

#[cfg(test)]
mod tests {
    use super::{window_scale, MIXER_DESIGN_HEIGHT, MIXER_DESIGN_WIDTH};
    use gpui_kit::{px, size};

    #[test]
    fn design_window_is_scale_one() {
        let scale = window_scale(
            size(px(MIXER_DESIGN_WIDTH), px(MIXER_DESIGN_HEIGHT)),
            MIXER_DESIGN_WIDTH,
            MIXER_DESIGN_HEIGHT,
        );
        assert!((scale - 1.0).abs() < 1e-5);
    }

    #[test]
    fn tighter_axis_sets_the_scale() {
        let scale = window_scale(
            size(px(800.0), px(MIXER_DESIGN_HEIGHT)),
            MIXER_DESIGN_WIDTH,
            MIXER_DESIGN_HEIGHT,
        );
        assert!((scale - 0.5).abs() < 1e-5);
    }
}

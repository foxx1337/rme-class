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

/// Mixer chrome: `p_3` and the gap between the strip column and the right panel.
pub const MIXER_PAD: f32 = 12.0;
pub const MIXER_PANEL_GAP: f32 = 12.0;
/// Gap between strip pairs in a row (`gap_2`).
pub const MIXER_ROW_GAP: f32 = 8.0;
/// `text_xs` at scale 1.
pub const TEXT_XS: f32 = 12.0;
/// `text_sm` at scale 1.
pub const TEXT_SM: f32 = 14.0;
/// `gap_1` at scale 1.
pub const GAP_1: f32 = 4.0;
/// `gap_2` and `p_2` at scale 1.
pub const GAP_2: f32 = 8.0;
/// Small button height (`h_6`) at scale 1.
pub const BUTTON_SM: f32 = 24.0;
/// Small input height (`h_8`) at scale 1.
pub const INPUT_SM: f32 = 32.0;

/// Width left for the three strip rows after padding, the panel gap, and the
/// right-hand panel including its scrollbar gutter.
pub fn strip_column_width(window_width: f32, scale: f32, panel_width: f32, gutter: f32) -> f32 {
    let used = (MIXER_PAD * 2.0 + MIXER_PANEL_GAP + panel_width + gutter) * scale;
    (window_width - used).max(1.0)
}

/// Shrink `scale` so `content_width` at that scale fits in `available`.
pub fn fit_scale(scale: f32, content_width: f32, available: f32) -> f32 {
    if content_width <= available || content_width <= 0.0 {
        scale
    } else {
        (scale * available / content_width).max(0.05)
    }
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
    use super::{
        fit_scale, strip_column_width, window_scale, MIXER_DESIGN_HEIGHT, MIXER_DESIGN_WIDTH,
    };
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

    #[test]
    fn strip_column_subtracts_panel_and_gutter() {
        let width = strip_column_width(1600.0, 1.0, 260.0, 16.0);
        assert!((width - 1288.0).abs() < 1e-3);
    }

    #[test]
    fn fit_scale_shrinks_an_overflowing_row() {
        let fitted = fit_scale(1.0, 1500.0, 1288.0);
        assert!(fitted < 1.0);
        assert!((1500.0 * fitted - 1288.0).abs() < 1e-3);
        assert!((fit_scale(1.0, 1000.0, 1288.0) - 1.0).abs() < 1e-5);
    }

    #[test]
    fn strip_text_follows_strip_scale() {
        assert!((f32::from(super::scaled(super::TEXT_XS, 0.5)) - 6.0).abs() < 1e-5);
        assert!((f32::from(super::scaled(super::GAP_2, 0.5)) - 4.0).abs() < 1e-5);
    }
}

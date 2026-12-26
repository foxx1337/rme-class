//! Vertical peak meter with GTK-style color zones.

use gpui_kit::component::ActiveTheme;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::db::VolumeScale;
use crate::scale::scaled;

const METER_WIDTH: f32 = 8.0;
const METER_GAP: f32 = 3.0;
const HIGH_DB: f32 = -6.0;
const CLIP_DB: f32 = 0.0;

/// Single vertical peak meter. `-inf` draws empty.
#[derive(IntoElement)]
pub struct LevelMeter {
    id: SharedString,
    peak_db: f32,
    height: Pixels,
    scale: VolumeScale,
    ui_scale: f32,
}

impl LevelMeter {
    pub fn new(id: impl Into<SharedString>, peak_db: f32) -> Self {
        Self {
            id: id.into(),
            peak_db,
            height: px(160.),
            scale: VolumeScale::mixer(),
            ui_scale: 1.0,
        }
    }

    pub fn height(mut self, height: Pixels) -> Self {
        self.height = height;
        self
    }

    pub fn ui_scale(mut self, scale: f32) -> Self {
        self.ui_scale = scale;
        self
    }
}

impl RenderOnce for LevelMeter {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let height = f32::from(self.height) * self.ui_scale;
        let peak = if self.scale.is_neg_inf(self.peak_db) {
            None
        } else {
            Some(self.peak_db.clamp(self.scale.min_db, self.scale.max_db))
        };

        div()
            .id(self.id)
            .relative()
            .w(scaled(METER_WIDTH, self.ui_scale))
            .h(px(height))
            .rounded_sm()
            .bg(theme.muted)
            .when_some(peak, |this, peak| {
                this.child(zone_fill(
                    self.scale,
                    self.scale.min_db,
                    peak.min(HIGH_DB),
                    height,
                    theme.success,
                ))
                .when(peak > HIGH_DB, |this| {
                    this.child(zone_fill(
                        self.scale,
                        HIGH_DB,
                        peak.min(CLIP_DB),
                        height,
                        theme.warning,
                    ))
                })
                .when(peak > CLIP_DB, |this| {
                    this.child(zone_fill(self.scale, CLIP_DB, peak, height, theme.danger))
                })
            })
    }
}

fn zone_fill(
    scale: VolumeScale,
    from_db: f32,
    to_db: f32,
    height: f32,
    color: Hsla,
) -> impl IntoElement {
    let bottom = scale.fraction(from_db) * height;
    let top = scale.fraction(to_db) * height;
    let fill_h = (top - bottom).max(0.0);
    div()
        .absolute()
        .left_0()
        .bottom(px(bottom))
        .w_full()
        .h(px(fill_h))
        .bg(color)
}

/// Left/right peak meters for a stereo strip.
#[derive(IntoElement)]
pub struct MeterPair {
    id: SharedString,
    left_db: f32,
    right_db: f32,
    height: Pixels,
    ui_scale: f32,
}

impl MeterPair {
    pub fn new(id: impl Into<SharedString>, left_db: f32, right_db: f32) -> Self {
        Self {
            id: id.into(),
            left_db,
            right_db,
            height: px(160.),
            ui_scale: 1.0,
        }
    }

    pub fn height(mut self, height: Pixels) -> Self {
        self.height = height;
        self
    }

    pub fn ui_scale(mut self, scale: f32) -> Self {
        self.ui_scale = scale;
        self
    }
}

impl RenderOnce for MeterPair {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        div()
            .flex()
            .gap(scaled(METER_GAP, self.ui_scale))
            .child(
                LevelMeter::new(format!("{}-l", self.id), self.left_db)
                    .height(self.height)
                    .ui_scale(self.ui_scale),
            )
            .child(
                LevelMeter::new(format!("{}-r", self.id), self.right_db)
                    .height(self.height)
                    .ui_scale(self.ui_scale),
            )
    }
}

/// Map a peak dB onto the mixer meter span. `-inf` stays silent.
pub fn clamp_peak(db: f32) -> f32 {
    let scale = VolumeScale::mixer();
    if scale.is_neg_inf(db) {
        f32::NEG_INFINITY
    } else {
        db.clamp(scale.min_db, scale.max_db)
    }
}

#[cfg(test)]
mod tests {
    use super::clamp_peak;

    #[test]
    fn clamp_peak_floors_silence() {
        assert!(clamp_peak(f32::NEG_INFINITY).is_infinite());
        assert!(clamp_peak(-80.0).is_infinite());
        assert!((clamp_peak(-12.0) + 12.0).abs() < 1e-5);
        assert!((clamp_peak(9.0) - 6.0).abs() < 1e-5);
    }
}

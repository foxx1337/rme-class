//! Mixer fader scale: dB range, step, and `-inf`.

/// UCX II mix send and output volume: `-inf` at -65 dB, top at +6 dB.
pub const MIX_MIN_DB: f32 = -65.0;
pub const MIX_MAX_DB: f32 = 6.0;
pub const MIX_STEP_DB: f32 = 0.1;
pub const MIX_NEG_INF_DB: f32 = -65.0;

/// Linear-in-dB fader range used by [`crate::VolumeFader`] and [`crate::VolumePair`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VolumeScale {
    pub min_db: f32,
    pub max_db: f32,
    pub step_db: f32,
    /// Values at or below this threshold display and store as `-inf`.
    pub neg_inf_db: f32,
}

impl Default for VolumeScale {
    fn default() -> Self {
        Self::mixer()
    }
}

impl VolumeScale {
    /// Defaults matching oscmix / TotalMix UCX II faders.
    pub const fn mixer() -> Self {
        Self {
            min_db: MIX_MIN_DB,
            max_db: MIX_MAX_DB,
            step_db: MIX_STEP_DB,
            neg_inf_db: MIX_NEG_INF_DB,
        }
    }

    pub fn span(self) -> f32 {
        (self.max_db - self.min_db).max(f32::EPSILON)
    }

    pub fn is_neg_inf(self, db: f32) -> bool {
        db.is_infinite() && db.is_sign_negative() || db <= self.neg_inf_db
    }

    /// Snap, clamp, and collapse the floor to `-inf`.
    pub fn normalize(self, db: f32) -> f32 {
        if self.is_neg_inf(db) {
            return f32::NEG_INFINITY;
        }
        let stepped = if self.step_db > 0.0 {
            (db / self.step_db).round() * self.step_db
        } else {
            db
        };
        let clamped = stepped.clamp(self.min_db, self.max_db);
        if self.is_neg_inf(clamped) {
            f32::NEG_INFINITY
        } else {
            clamped
        }
    }

    /// Finite dB used to place the thumb. `-inf` sits at `min_db`.
    pub fn thumb_db(self, db: f32) -> f32 {
        if self.is_neg_inf(db) {
            self.min_db
        } else {
            db.clamp(self.min_db, self.max_db)
        }
    }

    /// 0.0 at the bottom (`min_db` / `-inf`), 1.0 at the top (`max_db`).
    pub fn fraction(self, db: f32) -> f32 {
        ((self.thumb_db(db) - self.min_db) / self.span()).clamp(0.0, 1.0)
    }

    pub fn db_from_fraction(self, fraction: f32) -> f32 {
        let db = self.min_db + fraction.clamp(0.0, 1.0) * self.span();
        self.normalize(db)
    }

    /// Move `db` by `steps` fader steps. `-inf` is treated as `min_db`.
    pub fn step_by(self, db: f32, steps: f32) -> f32 {
        self.normalize(self.thumb_db(db) + steps * self.step_db)
    }

    /// Map a pointer Y in a top-origin track to dB. Top is `max_db`.
    pub fn db_from_track_y(self, y: f32, height: f32) -> f32 {
        if height <= 0.0 {
            return f32::NEG_INFINITY;
        }
        let fraction = 1.0 - (y / height).clamp(0.0, 1.0);
        self.db_from_fraction(fraction)
    }

    pub fn format(self, db: f32) -> String {
        if self.is_neg_inf(db) {
            "-inf".to_string()
        } else {
            format!("{:+.1} dB", self.thumb_db(db))
        }
    }

    fn box_decimals(self) -> usize {
        if self.step_db > 0.0 && self.step_db < 0.1 {
            2
        } else {
            1
        }
    }

    /// Compact text for the fader's numeric box.
    pub fn format_box(self, db: f32) -> String {
        if self.is_neg_inf(db) {
            "-inf".to_string()
        } else if self.box_decimals() == 2 {
            format!("{:.2}", self.thumb_db(db))
        } else {
            format!("{:.1}", self.thumb_db(db))
        }
    }

    /// Parse a typed fader value. Accepts `-inf`, optional `dB`, and plain numbers.
    pub fn parse_box(self, text: &str) -> Option<f32> {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return None;
        }
        let lower = trimmed.to_ascii_lowercase();
        let numeric = lower
            .strip_suffix("db")
            .map(str::trim)
            .unwrap_or(lower.as_str());
        if matches!(numeric, "-inf" | "-infinity" | "inf" | "+inf" | "infinity") {
            return Some(if numeric.starts_with('-') {
                f32::NEG_INFINITY
            } else {
                self.max_db
            });
        }
        numeric.parse::<f32>().ok().map(|db| self.normalize(db))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixer_defaults_match_ucxii() {
        let s = VolumeScale::mixer();
        assert_eq!(s.min_db, -65.0);
        assert_eq!(s.max_db, 6.0);
        assert_eq!(s.step_db, 0.1);
        assert_eq!(s.neg_inf_db, -65.0);
    }

    #[test]
    fn floor_is_neg_inf() {
        let s = VolumeScale::mixer();
        assert!(s.normalize(-65.0).is_infinite());
        assert!(s.normalize(-80.0).is_infinite());
        assert!(s.normalize(f32::NEG_INFINITY).is_infinite());
        assert_eq!(s.format(f32::NEG_INFINITY), "-inf");
        assert_eq!(s.format(-65.0), "-inf");
    }

    #[test]
    fn snaps_and_clamps() {
        let s = VolumeScale::mixer();
        assert!((s.normalize(0.04) - 0.0).abs() < 1e-5);
        assert!((s.normalize(0.06) - 0.1).abs() < 1e-5);
        assert!((s.normalize(12.0) - 6.0).abs() < 1e-5);
        assert_eq!(s.format(0.0), "+0.0 dB");
        assert_eq!(s.format(-12.3), "-12.3 dB");
        assert_eq!(s.format_box(0.0), "0.0");
        assert_eq!(s.format_box(f32::NEG_INFINITY), "-inf");
        let cal = VolumeScale {
            min_db: -6.0,
            max_db: 6.0,
            step_db: 0.01,
            neg_inf_db: -100.0,
        };
        assert_eq!(cal.format_box(0.0), "0.00");
        assert_eq!(cal.format_box(-6.0), "-6.00");
        assert_eq!(cal.format_box(1.25), "1.25");
    }

    #[test]
    fn parse_box_accepts_numbers_and_inf() {
        let s = VolumeScale::mixer();
        assert!((s.parse_box("-12.3").unwrap() + 12.3).abs() < 1e-5);
        assert!((s.parse_box("+0.0 dB").unwrap() - 0.0).abs() < 1e-5);
        assert!(s.parse_box("-inf").unwrap().is_infinite());
        assert!(s.parse_box("-65").unwrap().is_infinite());
        assert!((s.parse_box("12").unwrap() - 6.0).abs() < 1e-5);
        assert!(s.parse_box("").is_none());
        assert!(s.parse_box("-").is_none());
    }

    #[test]
    fn track_y_maps_top_to_max() {
        let s = VolumeScale::mixer();
        assert!((s.thumb_db(s.db_from_track_y(0.0, 100.0)) - 6.0).abs() < 1e-4);
        assert!(s.is_neg_inf(s.db_from_track_y(100.0, 100.0)));
        let mid = s.db_from_track_y(50.0, 100.0);
        assert!((s.thumb_db(mid) - (-29.5)).abs() < 0.15);
    }

    #[test]
    fn step_by_leaves_inf_and_clamps() {
        let s = VolumeScale::mixer();
        assert!((s.step_by(0.0, 1.0) - 0.1).abs() < 1e-5);
        assert!((s.step_by(0.0, -1.0) + 0.1).abs() < 1e-5);
        assert!((s.step_by(0.0, 10.0) - 1.0).abs() < 1e-5);
        assert!((s.step_by(f32::NEG_INFINITY, 1.0) + 64.9).abs() < 1e-5);
        assert!(s.step_by(f32::NEG_INFINITY, -1.0).is_infinite());
        assert!((s.step_by(6.0, 1.0) - 6.0).abs() < 1e-5);
        assert!(s.normalize(s.min_db).is_infinite());
        assert!((s.normalize(s.max_db) - 6.0).abs() < 1e-5);
    }
}

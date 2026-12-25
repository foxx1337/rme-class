//! Stereo-linked pair of fader values.

use crate::db::VolumeScale;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChannelSide {
    Left,
    Right,
}

/// One linked fader in stereo, two independent faders in mono.
///
/// Linking restores the louder side and balance from the two mono levels.
/// Unlinking applies stereo balance so the quieter side drops and the louder
/// side stays at the stereo level.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StereoVolume {
    pub scale: VolumeScale,
    pub stereo: bool,
    left_db: f32,
    right_db: f32,
}

impl Default for StereoVolume {
    fn default() -> Self {
        Self::new(VolumeScale::mixer(), true, 0.0, 0.0)
    }
}

impl StereoVolume {
    pub fn new(scale: VolumeScale, stereo: bool, left_db: f32, right_db: f32) -> Self {
        let mut this = Self {
            scale,
            stereo: false,
            left_db: scale.normalize(left_db),
            right_db: scale.normalize(right_db),
        };
        this.set_stereo(stereo);
        this
    }

    pub fn left_db(self) -> f32 {
        self.left_db
    }

    pub fn right_db(self) -> f32 {
        self.right_db
    }

    pub fn db(self, side: ChannelSide) -> f32 {
        match side {
            ChannelSide::Left => self.left_db,
            ChannelSide::Right => self.right_db,
        }
    }

    pub fn set_left(&mut self, db: f32) {
        self.set_side(ChannelSide::Left, db);
    }

    pub fn set_right(&mut self, db: f32) {
        self.set_side(ChannelSide::Right, db);
    }

    pub fn set_side(&mut self, side: ChannelSide, db: f32) {
        let db = self.scale.normalize(db);
        match side {
            ChannelSide::Left => {
                self.left_db = db;
                if self.stereo {
                    self.right_db = db;
                }
            }
            ChannelSide::Right => {
                self.right_db = db;
                if self.stereo {
                    self.left_db = db;
                }
            }
        }
    }

    /// Stereo: one linked pair. Mono: two independent controls.
    ///
    /// Turning stereo on copies left onto right.
    pub fn set_stereo(&mut self, stereo: bool) {
        self.stereo = stereo;
        if stereo {
            self.right_db = self.left_db;
        }
    }

    /// Restore a stereo pair from the louder mono side, then link.
    pub fn link_from_louder(&mut self) {
        let louder = louder_db(self.left_db, self.right_db);
        self.left_db = louder;
        self.right_db = louder;
        self.stereo = true;
    }
}

/// Linear-gain stereo balance. The louder side stays at `stereo_db`.
///
/// Center leaves both sides equal. Fully left mutes the right side (`-inf`).
/// Fully right mutes the left side. Gain on the attenuated side is
/// `(100 - |balance|) / 100`.
pub fn apply_balance_split(scale: VolumeScale, stereo_db: f32, balance: i16) -> (f32, f32) {
    let balance = balance.clamp(-100, 100);
    let (gain_l, gain_r) = if balance < 0 {
        (1.0, (100 + balance) as f32 / 100.0)
    } else if balance > 0 {
        ((100 - balance) as f32 / 100.0, 1.0)
    } else {
        (1.0, 1.0)
    };
    (
        attenuate_db(scale, stereo_db, gain_l),
        attenuate_db(scale, stereo_db, gain_r),
    )
}

fn attenuate_db(scale: VolumeScale, db: f32, gain: f32) -> f32 {
    if gain <= 0.0 || scale.is_neg_inf(db) {
        f32::NEG_INFINITY
    } else {
        scale.normalize(scale.thumb_db(db) + 20.0 * gain.log10())
    }
}

/// Inverse of [`apply_balance_split`]. Stereo level is the louder side.
/// Balance is recovered from the linear gain ratio of the quieter side.
pub fn join_from_mono(scale: VolumeScale, left_db: f32, right_db: f32) -> (f32, i16) {
    let stereo_db = louder_db(left_db, right_db);
    if scale.is_neg_inf(stereo_db) {
        return (f32::NEG_INFINITY, 0);
    }
    let left = scale.thumb_db(left_db);
    let right = scale.thumb_db(right_db);
    let left_inf = scale.is_neg_inf(left_db);
    let right_inf = scale.is_neg_inf(right_db);
    let balance = if left_inf && !right_inf {
        100
    } else if right_inf && !left_inf {
        -100
    } else if (left - right).abs() < 1e-4 {
        0
    } else if left > right {
        let gain_r = 10f32.powf((right - left) / 20.0);
        -((100.0 * (1.0 - gain_r)).round() as i16)
    } else {
        let gain_l = 10f32.powf((left - right) / 20.0);
        (100.0 * (1.0 - gain_l)).round() as i16
    };
    (scale.normalize(stereo_db), balance.clamp(-100, 100))
}

fn louder_db(left: f32, right: f32) -> f32 {
    let left_inf = left.is_infinite() && left.is_sign_negative();
    let right_inf = right.is_infinite() && right.is_sign_negative();
    if left_inf {
        right
    } else if right_inf {
        left
    } else if left >= right {
        left
    } else {
        right
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stereo_moves_both_sides() {
        let mut v = StereoVolume::new(VolumeScale::mixer(), true, 0.0, 0.0);
        v.set_left(-12.0);
        assert!((v.left_db() + 12.0).abs() < 1e-5);
        assert!((v.right_db() + 12.0).abs() < 1e-5);
        v.set_right(-3.5);
        assert!((v.left_db() + 3.5).abs() < 1e-5);
        assert!((v.right_db() + 3.5).abs() < 1e-5);
    }

    #[test]
    fn mono_is_independent() {
        let mut v = StereoVolume::new(VolumeScale::mixer(), false, -6.0, -12.0);
        v.set_left(-1.0);
        assert!((v.left_db() + 1.0).abs() < 1e-5);
        assert!((v.right_db() + 12.0).abs() < 1e-5);
        v.set_right(f32::NEG_INFINITY);
        assert!(v.right_db().is_infinite());
        assert!((v.left_db() + 1.0).abs() < 1e-5);
    }

    #[test]
    fn split_keeps_values_link_copies_left() {
        let mut v = StereoVolume::new(VolumeScale::mixer(), true, -4.0, -4.0);
        v.set_stereo(false);
        assert!(!v.stereo);
        assert!((v.left_db() + 4.0).abs() < 1e-5);
        assert!((v.right_db() + 4.0).abs() < 1e-5);
        v.set_left(-2.0);
        v.set_right(-8.0);
        v.set_stereo(true);
        assert!(v.stereo);
        assert!((v.left_db() + 2.0).abs() < 1e-5);
        assert!((v.right_db() + 2.0).abs() < 1e-5);
    }

    #[test]
    fn balance_split_center_and_extremes() {
        let scale = VolumeScale::mixer();
        let (l, r) = apply_balance_split(scale, 0.0, 0);
        assert!((l - 0.0).abs() < 1e-5);
        assert!((r - 0.0).abs() < 1e-5);

        let (l, r) = apply_balance_split(scale, 0.0, -100);
        assert!((l - 0.0).abs() < 1e-5);
        assert!(r.is_infinite());

        let (l, r) = apply_balance_split(scale, 0.0, 100);
        assert!(l.is_infinite());
        assert!((r - 0.0).abs() < 1e-5);

        let (l, r) = apply_balance_split(scale, 0.0, -50);
        assert!((l - 0.0).abs() < 1e-5);
        assert!((r + 6.0).abs() < 0.15);
    }

    #[test]
    fn join_restores_level_and_balance() {
        let scale = VolumeScale::mixer();
        let (level, balance) = join_from_mono(scale, 0.0, 0.0);
        assert!((level - 0.0).abs() < 1e-5);
        assert_eq!(balance, 0);

        let (l, r) = apply_balance_split(scale, 0.0, -50);
        let (level, balance) = join_from_mono(scale, l, r);
        assert!((level - 0.0).abs() < 1e-5);
        assert_eq!(balance, -50);

        let (level, balance) = join_from_mono(scale, 0.0, f32::NEG_INFINITY);
        assert!((level - 0.0).abs() < 1e-5);
        assert_eq!(balance, -100);

        let (level, balance) = join_from_mono(scale, f32::NEG_INFINITY, -3.0);
        assert!((level + 3.0).abs() < 1e-5);
        assert_eq!(balance, 100);
    }
}

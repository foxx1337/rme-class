//! Stereo-linked pair of fader values.

use crate::db::VolumeScale;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChannelSide {
    Left,
    Right,
}

/// One linked fader in stereo, two independent faders in mono.
///
/// Linking copies left onto right. Unlinking keeps the current left and right
/// values so a split pair starts matched.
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
}

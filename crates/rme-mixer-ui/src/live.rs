//! Snapshot values used to drive approved strip and pop-out controls.

/// Settings pop-out values for one strip side.
#[derive(Clone, Debug, PartialEq)]
pub struct SettingsValues {
    pub phantom_48v: bool,
    pub hi_z: bool,
    pub autoset: bool,
    pub ms_proc: bool,
    pub phase_l: bool,
    pub phase_r: bool,
    pub reflevel: usize,
    pub crossfeed: i16,
    pub width: i16,
    pub gain_db: f32,
    pub fx_db: f32,
    pub volume_cal_db: f32,
}

impl Default for SettingsValues {
    fn default() -> Self {
        Self {
            phantom_48v: false,
            hi_z: false,
            autoset: false,
            ms_proc: false,
            phase_l: false,
            phase_r: false,
            reflevel: 0,
            crossfeed: 0,
            width: 100,
            gain_db: 0.0,
            fx_db: 0.0,
            volume_cal_db: 0.0,
        }
    }
}

/// EQ pop-out values for one strip.
#[derive(Clone, Debug, PartialEq)]
pub struct EqValues {
    pub eq: bool,
    pub band_type: [usize; 3],
    pub gain_db: [f32; 3],
    pub freq: [f32; 3],
    pub q: [f32; 3],
    pub lowcut: bool,
    pub lowcut_slope: usize,
    pub lowcut_freq: i16,
}

impl Default for EqValues {
    fn default() -> Self {
        Self {
            eq: false,
            band_type: [0, 0, 0],
            gain_db: [0.0, 0.0, 0.0],
            freq: [100.0, 1000.0, 8000.0],
            q: [0.7, 0.7, 0.7],
            lowcut: false,
            lowcut_slope: 1,
            lowcut_freq: 80,
        }
    }
}

/// Dynamics and Auto Level pop-out values for one strip.
#[derive(Clone, Debug, PartialEq)]
pub struct DynamicsValues {
    pub dynamics: bool,
    pub autolevel: bool,
    pub gain_db: f32,
    pub attack: f32,
    pub release: f32,
    pub comp_thres_db: f32,
    pub comp_ratio: f32,
    pub exp_thres_db: f32,
    pub exp_ratio: f32,
    pub max_gain_db: f32,
    pub headroom_db: f32,
    pub rise_time: f32,
}

impl Default for DynamicsValues {
    fn default() -> Self {
        Self {
            dynamics: false,
            autolevel: false,
            gain_db: 0.0,
            attack: 0.0,
            release: 100.0,
            comp_thres_db: 0.0,
            comp_ratio: 1.0,
            exp_thres_db: 0.0,
            exp_ratio: 1.0,
            max_gain_db: 0.0,
            headroom_db: 3.0,
            rise_time: 1.0,
        }
    }
}

/// Live values for one stereo pair strip.
#[derive(Clone, Debug, PartialEq)]
pub struct StripLive {
    pub stereo: bool,
    pub mute_l: bool,
    pub mute_r: bool,
    pub solo_l: bool,
    pub solo_r: bool,
    pub left_db: f32,
    pub right_db: f32,
    pub balance: i16,
    pub pan_l: i16,
    pub pan_r: i16,
    pub peak_l: f32,
    pub peak_r: f32,
    pub settings_stereo: SettingsValues,
    pub settings_l: SettingsValues,
    pub settings_r: SettingsValues,
    pub eq_stereo: EqValues,
    pub eq_l: EqValues,
    pub eq_r: EqValues,
    pub dynamics_stereo: DynamicsValues,
    pub dynamics_l: DynamicsValues,
    pub dynamics_r: DynamicsValues,
}

impl Default for StripLive {
    fn default() -> Self {
        Self {
            stereo: true,
            mute_l: false,
            mute_r: false,
            solo_l: false,
            solo_r: false,
            left_db: 0.0,
            right_db: 0.0,
            balance: 0,
            pan_l: 0,
            pan_r: 0,
            peak_l: f32::NEG_INFINITY,
            peak_r: f32::NEG_INFINITY,
            settings_stereo: SettingsValues::default(),
            settings_l: SettingsValues::default(),
            settings_r: SettingsValues::default(),
            eq_stereo: EqValues::default(),
            eq_l: EqValues::default(),
            eq_r: EqValues::default(),
            dynamics_stereo: DynamicsValues::default(),
            dynamics_l: DynamicsValues::default(),
            dynamics_r: DynamicsValues::default(),
        }
    }
}

impl StripLive {
    /// Compare strip controls while ignoring meter peaks.
    pub fn same_controls(&self, other: &Self) -> bool {
        let mut left = self.clone();
        left.peak_l = other.peak_l;
        left.peak_r = other.peak_r;
        left == *other
    }
}

#[cfg(test)]
mod tests {
    use super::StripLive;

    #[test]
    fn same_controls_ignores_peaks() {
        let mut left = StripLive::default();
        let mut right = StripLive::default();
        left.peak_l = -12.0;
        right.peak_r = -6.0;
        assert!(left.same_controls(&right));
        right.dynamics_stereo.dynamics = true;
        assert!(!left.same_controls(&right));
    }
}

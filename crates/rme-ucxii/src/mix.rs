//! Mix matrix math ported from oscmix.c setlevel/calclevel/setmixlevel.

use crate::map::{INPUTS, OUTPUTS, SOURCES};

const PI: f32 = std::f32::consts::PI;

/// UI mix send: dB, pan -100..100, width -100..100.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MixSend {
    pub db: f32,
    pub pan: i16,
    pub width: i16,
}

impl Default for MixSend {
    fn default() -> Self {
        Self {
            db: f32::NEG_INFINITY,
            pan: 0,
            width: 100,
        }
    }
}

/// Internal linear level used by calclevel/setlevel.
#[derive(Clone, Copy, Debug)]
pub struct Level {
    pub vol: f32,
    pub pan: i16,
    pub width: i16,
}

impl Default for Level {
    fn default() -> Self {
        Self {
            vol: 0.0,
            pan: 0,
            width: 100,
        }
    }
}

pub fn db_to_linear(db: f32) -> f32 {
    if db <= -65.0 || db.is_infinite() && db.is_sign_negative() {
        0.0
    } else {
        10f32.powf(db / 20.0)
    }
}

pub fn linear_to_db(vol: f32) -> f32 {
    if vol > 0.0 {
        20.0 * vol.log10()
    } else {
        f32::NEG_INFINITY
    }
}

/// Pack a linear mix gain into the MIX_LEVEL register payload.
/// Negative gain inverts playback phase. Zero stays off.
pub fn pack_mix_level(level: f32) -> u16 {
    if level == 0.0 || !level.is_finite() {
        return 0;
    }
    let sign = if level < 0.0 { -1 } else { 1 };
    let mut val = (level.abs() * 0x8000 as f32).round() as i32;
    if val > 0x10000 {
        val = 0x10000;
    }
    if val > 0x4000 {
        val = (val >> 3) - 0x8000;
    }
    let packed = val as u16;
    if sign < 0 {
        let low = packed & 0x7fff;
        let neg = (!low).wrapping_add(1) & 0x7fff;
        (packed & 0x8000) | neg
    } else {
        packed
    }
}

const MS_SCALE: f32 = std::f32::consts::FRAC_1_SQRT_2;

/// Hardware MIX_LEVEL gain for one cell. Playback M/S and phase are applied here.
/// The stored matrix stays the logical send so faders keep the unmuted level.
pub fn hardware_mix_gain(matrix: &MixMatrix, flags: &SourceFlags, out: usize, src: usize) -> f32 {
    if out >= OUTPUTS || src >= SOURCES {
        return 0.0;
    }
    if flags.mute[src] {
        return 0.0;
    }
    let mut gain = matrix.cells[out][src];
    if src >= INPUTS {
        let pair = src & !1;
        if flags.stereo[pair] && flags.ms_proc[pair] && pair + 1 < SOURCES {
            let left = matrix.cells[out][pair];
            let right = matrix.cells[out][pair + 1];
            gain = if src == pair {
                (left + right) * MS_SCALE
            } else {
                (left - right) * MS_SCALE
            };
        }
        if flags.phase[src] {
            gain = -gain;
        }
    }
    gain
}

/// Per-source stereo/mute/width, length 40 (inputs then playbacks).
#[derive(Clone, Debug)]
pub struct SourceFlags {
    pub stereo: [bool; SOURCES],
    pub mute: [bool; SOURCES],
    pub width: [i16; SOURCES],
    /// Playback phase invert. Applied as a negative MIX_LEVEL gain.
    pub phase: [bool; SOURCES],
    /// Playback M/S processing on a stereo pair. Applied to mix coefficients.
    pub ms_proc: [bool; SOURCES],
}

impl Default for SourceFlags {
    fn default() -> Self {
        let mut stereo = [false; SOURCES];
        for i in INPUTS..SOURCES {
            stereo[i] = true;
        }
        Self {
            stereo,
            mute: [false; SOURCES],
            width: [100; SOURCES],
            phase: [false; SOURCES],
            ms_proc: [false; SOURCES],
        }
    }
}

/// Linear mix matrix: `mix[out][source]`.
#[derive(Clone, Debug)]
pub struct MixMatrix {
    pub cells: [[f32; SOURCES]; OUTPUTS],
    pub output_stereo: [bool; OUTPUTS],
}

impl Default for MixMatrix {
    fn default() -> Self {
        Self {
            cells: [[0.0; SOURCES]; OUTPUTS],
            output_stereo: [false; OUTPUTS],
        }
    }
}

fn even_source(flags: &SourceFlags, src: usize, instereo: bool) -> (usize, bool) {
    let mut instereo = instereo && flags.stereo[src];
    let mut src = src;
    if instereo && src & 1 == 1 {
        src -= 1;
    }
    if !flags.stereo[src] {
        instereo = false;
    }
    (src, instereo)
}

fn even_output(matrix: &MixMatrix, out: usize) -> usize {
    if matrix.output_stereo[out] && out & 1 == 1 {
        out - 1
    } else {
        out
    }
}

/// Port of `calclevel`.
pub fn calc_level(
    matrix: &MixMatrix,
    flags: &SourceFlags,
    out: usize,
    src: usize,
    instereo: bool,
) -> Level {
    let (src, instereo) = even_source(flags, src, instereo);
    let out = even_output(matrix, out);
    let mut l = Level::default();
    if matrix.output_stereo[out] {
        let ll = matrix.cells[out][src];
        let lr = matrix.cells[out + 1][src];
        if instereo {
            let rl = matrix.cells[out][src + 1];
            let rr = matrix.cells[out + 1][src + 1];
            let w = if ll + rl == 0.0 {
                1.0
            } else {
                2.0 * ll / (ll + rl) - 1.0
            };
            if ll < rr {
                l.vol = 2.0 * rr / (1.0 + w);
                l.pan = (100.0 * (1.0 - ll / rr)).round() as i16;
            } else {
                l.vol = 2.0 * ll / (1.0 + w);
                l.pan = if ll == 0.0 {
                    0
                } else {
                    (100.0 * (rr / ll - 1.0)).round() as i16
                };
            }
            l.width = (100.0 * w).round() as i16;
        } else {
            l.vol = (ll * ll + lr * lr).sqrt();
            if l.vol == 0.0 {
                l.pan = 0;
            } else {
                l.pan = ((ll / l.vol).acos() * 400.0 / PI - 100.0).round() as i16;
            }
        }
    } else {
        let ll = matrix.cells[out][src];
        if instereo {
            let rl = matrix.cells[out][src + 1];
            if ll < rl {
                l.vol = 2.0 * rl;
                l.pan = (100.0 * (1.0 - ll / rl)).round() as i16;
            } else {
                l.vol = 2.0 * ll;
                l.pan = if ll == 0.0 {
                    0
                } else {
                    (100.0 * (rl / ll - 1.0)).round() as i16
                };
            }
        } else {
            l.vol = ll;
            l.pan = 0;
        }
    }
    l
}

/// Writes produced by `setlevel`: linear cells plus MIX_LEVEL writes.
#[derive(Clone, Debug, Default)]
pub struct MixWrites {
    pub levels: Vec<(u8, u8, f32)>,
}

/// Port of `setlevel`. Updates the matrix. MIX_LEVEL writes are skipped for muted sources.
pub fn set_level(
    matrix: &mut MixMatrix,
    flags: &SourceFlags,
    out: usize,
    src: usize,
    instereo: bool,
    level: &Level,
) -> MixWrites {
    let (src, instereo) = even_source(flags, src, instereo);
    let out = even_output(matrix, out);
    let mut writes = MixWrites::default();
    let muted = flags.mute[src];
    let muted_r = if src + 1 < SOURCES {
        flags.mute[src + 1]
    } else {
        muted
    };

    if matrix.output_stereo[out] {
        if instereo {
            let w = level.width as f32 / 100.0;
            let (ll, lr, rl, rr) = if level.pan > 0 {
                (
                    (100 - level.pan) as f32 * (1.0 + w) / 200.0 * level.vol,
                    (1.0 - w) / 2.0 * level.vol,
                    (100 - level.pan) as f32 * (1.0 - w) / 200.0 * level.vol,
                    (1.0 + w) / 2.0 * level.vol,
                )
            } else {
                (
                    (1.0 + w) / 2.0 * level.vol,
                    (100 + level.pan) as f32 * (1.0 - w) / 200.0 * level.vol,
                    (1.0 - w) / 2.0 * level.vol,
                    (100 + level.pan) as f32 * (1.0 + w) / 200.0 * level.vol,
                )
            };
            matrix.cells[out][src + 1] = rl;
            matrix.cells[out + 1][src + 1] = rr;
            matrix.cells[out][src] = ll;
            matrix.cells[out + 1][src] = lr;
            if !muted {
                writes.levels.push((out as u8, src as u8, ll));
                writes.levels.push(((out + 1) as u8, src as u8, lr));
            }
            if !muted_r {
                writes.levels.push((out as u8, (src + 1) as u8, rl));
                writes.levels.push(((out + 1) as u8, (src + 1) as u8, rr));
            }
        } else {
            let theta = (level.pan as f32 + 100.0) * PI / 400.0;
            let ll = theta.cos() * level.vol;
            let lr = theta.sin() * level.vol;
            matrix.cells[out][src] = ll;
            matrix.cells[out + 1][src] = lr;
            if !muted {
                writes.levels.push((out as u8, src as u8, ll));
                writes.levels.push(((out + 1) as u8, src as u8, lr));
            }
        }
    } else if instereo {
        let (ll, rl) = if level.pan > 0 {
            (
                (100 - level.pan) as f32 / 200.0 * level.vol,
                level.vol / 2.0,
            )
        } else {
            (
                level.vol / 2.0,
                (100 + level.pan) as f32 / 200.0 * level.vol,
            )
        };
        matrix.cells[out][src + 1] = rl;
        matrix.cells[out][src] = ll;
        if !muted {
            writes.levels.push((out as u8, src as u8, ll));
        }
        if !muted_r {
            writes.levels.push((out as u8, (src + 1) as u8, rl));
        }
    } else {
        matrix.cells[out][src] = level.vol;
        if !muted {
            writes.levels.push((out as u8, src as u8, level.vol));
        }
    }
    writes
}

/// Apply hardware MIX dB or pan update (`newmix`) for a hardware input.
pub fn apply_newmix(
    matrix: &mut MixMatrix,
    flags: &mut SourceFlags,
    out: usize,
    inn: usize,
    val: i16,
) -> Option<MixSend> {
    if out >= OUTPUTS || inn >= INPUTS {
        return None;
    }
    if out & 1 == 1 && matrix.output_stereo[out] {
        return None;
    }
    let ispan = (val as u16) & 0x8000 != 0;
    let signed = {
        let v = (val as u16) & 0x7fff;
        ((v ^ 0x4000) as i32) - 0x4000
    };
    let mut level = calc_level(matrix, flags, out, inn, false);
    if ispan {
        level.pan = signed.clamp(-100, 100) as i16;
    } else {
        level.vol = if signed <= -650 {
            0.0
        } else {
            10f32.powf(signed as f32 / 200.0)
        };
        if level.vol > 2.0 {
            level.vol = 2.0;
        }
    }
    set_level(matrix, flags, out, inn, false, &level);
    let mut src = inn;
    if flags.stereo[inn] {
        if src & 1 == 1 {
            src -= 1;
        }
        let stereo_level = calc_level(matrix, flags, out, src, true);
        flags.width[src] = stereo_level.width;
        if src + 1 < SOURCES {
            flags.width[src + 1] = stereo_level.width;
        }
        Some(MixSend {
            db: linear_to_db(stereo_level.vol),
            pan: stereo_level.pan,
            width: stereo_level.width,
        })
    } else {
        Some(MixSend {
            db: linear_to_db(level.vol),
            pan: level.pan,
            width: flags.width[inn],
        })
    }
}

/// Snapshot mix send for UI.
pub fn mix_send_for(matrix: &MixMatrix, flags: &SourceFlags, out: usize, src: usize) -> MixSend {
    let instereo = flags.stereo[src];
    let level = calc_level(matrix, flags, out, src, instereo);
    MixSend {
        db: linear_to_db(level.vol),
        pan: level.pan,
        width: if instereo {
            level.width
        } else {
            flags.width[src]
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pack_mix_level_unity_and_half() {
        assert_eq!(pack_mix_level(0.0), 0);
        let unity = pack_mix_level(1.0);
        // 1.0 * 0x8000 = 0x8000 > 0x4000 => (0x8000 >> 3) - 0x8000 = 0x1000 - 0x8000
        assert_eq!(unity, ((0x8000 >> 3) - 0x8000) as u16);
        let half = pack_mix_level(0.5);
        assert_eq!(half, 0x4000);
        assert_eq!(pack_mix_level(-1.0), 0xf000);
        assert_eq!(pack_mix_level(-0.25), 0x6000);
    }

    #[test]
    fn playback_ms_and_phase_change_hardware_gain() {
        let mut matrix = MixMatrix::default();
        let mut flags = SourceFlags::default();
        flags.stereo[20] = true;
        flags.stereo[21] = true;
        matrix.cells[0][20] = 1.0;
        matrix.cells[0][21] = 0.0;
        flags.ms_proc[20] = true;
        flags.ms_proc[21] = true;
        let left = hardware_mix_gain(&matrix, &flags, 0, 20);
        let right = hardware_mix_gain(&matrix, &flags, 0, 21);
        assert!((left - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-5);
        assert!((right - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-5);
        flags.phase[20] = true;
        assert!(hardware_mix_gain(&matrix, &flags, 0, 20) < 0.0);
        flags.mute[20] = true;
        assert_eq!(hardware_mix_gain(&matrix, &flags, 0, 20), 0.0);
    }

    #[test]
    fn mono_mono_round_trip() {
        let mut matrix = MixMatrix::default();
        let flags = SourceFlags::default();
        let level = Level {
            vol: 0.5,
            pan: 0,
            width: 100,
        };
        set_level(&mut matrix, &flags, 0, 0, false, &level);
        assert!((matrix.cells[0][0] - 0.5).abs() < 1e-6);
        let back = calc_level(&matrix, &flags, 0, 0, false);
        assert!((back.vol - 0.5).abs() < 1e-6);
        assert_eq!(back.pan, 0);
    }

    #[test]
    fn mono_stereo_pan_center() {
        let mut matrix = MixMatrix::default();
        matrix.output_stereo[0] = true;
        matrix.output_stereo[1] = true;
        let flags = SourceFlags::default();
        let level = Level {
            vol: 1.0,
            pan: 0,
            width: 100,
        };
        set_level(&mut matrix, &flags, 0, 0, false, &level);
        let back = calc_level(&matrix, &flags, 0, 0, false);
        assert!((back.vol - 1.0).abs() < 1e-4);
        assert_eq!(back.pan, 0);
    }

    #[test]
    fn stereo_stereo_width() {
        let mut matrix = MixMatrix::default();
        matrix.output_stereo[0] = true;
        matrix.output_stereo[1] = true;
        let mut flags = SourceFlags::default();
        flags.stereo[0] = true;
        flags.stereo[1] = true;
        let level = Level {
            vol: 1.0,
            pan: 0,
            width: 100,
        };
        set_level(&mut matrix, &flags, 0, 0, true, &level);
        let back = calc_level(&matrix, &flags, 0, 0, true);
        assert!((back.vol - 1.0).abs() < 1e-3);
        assert_eq!(back.pan, 0);
        assert!((back.width - 100).abs() <= 1);
    }

    #[test]
    fn mute_skips_mix_level_writes() {
        let mut matrix = MixMatrix::default();
        let mut flags = SourceFlags::default();
        flags.mute[0] = true;
        let level = Level {
            vol: 1.0,
            pan: 0,
            width: 100,
        };
        let w = set_level(&mut matrix, &flags, 0, 0, false, &level);
        assert!(w.levels.is_empty());
        assert!((matrix.cells[0][0] - 1.0).abs() < 1e-6);
    }

    #[test]
    fn playback_source_write() {
        let mut matrix = MixMatrix::default();
        let flags = SourceFlags::default();
        let level = Level {
            vol: 0.25,
            pan: 0,
            width: 100,
        };
        // playback 0 is source 20, stereo by default
        let w = set_level(&mut matrix, &flags, 2, 20, true, &level);
        assert!(!w.levels.is_empty());
        assert!(matrix.cells[2][20] > 0.0 || matrix.cells[2][21] > 0.0);
    }

    #[test]
    fn newmix_db_updates_matrix() {
        let mut matrix = MixMatrix::default();
        let mut flags = SourceFlags::default();
        // 0 dB in tenths of dB? newmix uses val/200 for linear: 10^(val/200)
        // 0 -> vol 1.0
        let send = apply_newmix(&mut matrix, &mut flags, 0, 0, 0).unwrap();
        assert!((matrix.cells[0][0] - 1.0).abs() < 1e-5);
        assert!((send.db - 0.0).abs() < 0.01);
    }
}

//! Load and save AutoEq / Equalizer APO parametric presets for the 9-band Room EQ.

use crate::bind::{clamp_room_eq_channel, RoomEqBandLive, RoomEqChannelLive};

const GRID: usize = 96;
const TINY_GAIN_DB: f32 = 0.05;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PresetKind {
    Peak,
    LowShelf,
    HighShelf,
    LowPass,
    HighPass,
}

#[derive(Clone, Copy, Debug)]
struct PresetFilter {
    kind: PresetKind,
    freq: f32,
    gain_db: f32,
    q: f32,
}

/// Parse a preset and fit it onto one Room EQ channel.
///
/// Enable and delay stay as they are. The chosen format has no delay.
pub fn apply_preset_text(
    text: &str,
    current: &RoomEqChannelLive,
) -> Result<RoomEqChannelLive, String> {
    let filters = parse_parametric_eq_inner(text)?;
    let bands = fit_filters_to_room_eq(&filters);
    Ok(clamp_room_eq_channel(RoomEqChannelLive {
        enabled: current.enabled,
        delay_s: current.delay_s,
        bands,
    }))
}

/// Write the current 9 Room EQ bands as Equalizer APO parametric text.
///
/// No Preamp line and no delay. The loader accepts this text.
pub fn format_preset_text(channel: &RoomEqChannelLive) -> String {
    let mut text = String::new();
    for (index, band) in channel.bands.iter().enumerate() {
        let kind = apo_kind(index, band.kind);
        text.push_str(&format!(
            "Filter {}: ON {kind} Fc {} Hz Gain {:.1} dB Q {:.2}\n",
            index + 1,
            band.freq,
            band.gain_db,
            band.q
        ));
    }
    text
}

fn apo_kind(band: usize, kind: i16) -> &'static str {
    match (band, kind) {
        (0, 1) => "LSC",
        (0, 2) => "HP",
        (0, 3) => "LP",
        (7 | 8, 1) => "HSC",
        (7 | 8, 2) => "LP",
        (7 | 8, 3) => "HP",
        _ => "PK",
    }
}

pub fn parse_parametric_eq(text: &str) -> Result<Vec<PresetFilterPublic>, String> {
    parse_parametric_eq_inner(text).map(|filters| {
        filters
            .into_iter()
            .map(|filter| PresetFilterPublic {
                kind: match filter.kind {
                    PresetKind::Peak => "Peak",
                    PresetKind::LowShelf => "Low Shelf",
                    PresetKind::HighShelf => "High Shelf",
                    PresetKind::LowPass => "Low Pass",
                    PresetKind::HighPass => "High Pass",
                },
                freq: filter.freq,
                gain_db: filter.gain_db,
                q: filter.q,
            })
            .collect()
    })
}

/// Parsed filter, exposed for tests.
#[derive(Clone, Debug, PartialEq)]
pub struct PresetFilterPublic {
    pub kind: &'static str,
    pub freq: f32,
    pub gain_db: f32,
    pub q: f32,
}

fn parse_parametric_eq_inner(text: &str) -> Result<Vec<PresetFilter>, String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut filters = Vec::new();
    let mut saw_filter = false;
    for (index, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let lower = line.to_ascii_lowercase();
        if lower.starts_with("graphiceq:") {
            return Err(
                "GraphicEQ files have no filter type or Q. Use AutoEq ParametricEQ.txt.".into(),
            );
        }
        if lower.starts_with("preamp:") || lower.starts_with("channel:") {
            continue;
        }
        if lower.starts_with("include:") {
            return Err(
                "Include lines are not loaded. Open the ParametricEQ.txt file itself.".into(),
            );
        }
        if lower.starts_with("filter") {
            saw_filter = true;
            if let Some(filter) =
                parse_filter_line(line).map_err(|err| format!("Line {}: {err}", index + 1))?
            {
                filters.push(filter);
            }
            continue;
        }
        if looks_like_csv(line) {
            return Err(
                "CSV frequency responses are not parametric presets. Use AutoEq ParametricEQ.txt."
                    .into(),
            );
        }
        return Err(format!(
            "Line {}: not an Equalizer APO parametric preset line.",
            index + 1
        ));
    }
    if !saw_filter {
        return Err("No Filter lines found. Use AutoEq ParametricEQ.txt.".into());
    }
    if filters.is_empty() {
        return Err("Every filter is OFF. Nothing to load.".into());
    }
    Ok(filters)
}

fn looks_like_csv(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    lower.starts_with("frequency")
        || (line.contains(',') && line.chars().any(|c| c.is_ascii_digit()))
}

fn parse_filter_line(line: &str) -> Result<Option<PresetFilter>, String> {
    let tokens: Vec<&str> = line.split_whitespace().collect();
    if tokens.len() < 3 {
        return Err("incomplete Filter line".into());
    }
    if !tokens[0].eq_ignore_ascii_case("Filter") {
        return Err("expected Filter".into());
    }
    let state = tokens
        .iter()
        .position(|token| token.eq_ignore_ascii_case("ON") || token.eq_ignore_ascii_case("OFF"))
        .ok_or_else(|| "Filter line needs ON or OFF".to_string())?;
    if tokens[state].eq_ignore_ascii_case("OFF") {
        return Ok(None);
    }
    let kind_token = tokens
        .get(state + 1)
        .ok_or_else(|| "Filter line needs a type".to_string())?;
    let kind = parse_kind(kind_token)?;
    let freq = named_number(&tokens, "Fc").ok_or_else(|| "Filter line needs Fc".to_string())?;
    let gain_db = named_number(&tokens, "Gain").unwrap_or(0.0);
    let q = named_number(&tokens, "Q")
        .or_else(|| slope_to_q(named_number(&tokens, "S")))
        .unwrap_or(match kind {
            PresetKind::LowPass | PresetKind::HighPass => 0.7,
            _ => 0.7,
        });
    if matches!(
        kind,
        PresetKind::Peak | PresetKind::LowShelf | PresetKind::HighShelf
    ) && named_number(&tokens, "Gain").is_none()
    {
        return Err("peaking and shelf filters need Gain".into());
    }
    if !freq.is_finite() || freq <= 0.0 {
        return Err("Fc must be a positive frequency".into());
    }
    Ok(Some(PresetFilter {
        kind,
        freq,
        gain_db,
        q: if q.is_finite() && q > 0.0 { q } else { 0.7 },
    }))
}

fn parse_kind(token: &str) -> Result<PresetKind, String> {
    match token.to_ascii_uppercase().as_str() {
        "PK" | "PEQ" => Ok(PresetKind::Peak),
        "LSC" | "LS" | "LS6DB" | "LS12DB" => Ok(PresetKind::LowShelf),
        "HSC" | "HS" | "HS6DB" | "HS12DB" => Ok(PresetKind::HighShelf),
        "LP" | "LPQ" => Ok(PresetKind::LowPass),
        "HP" | "HPQ" => Ok(PresetKind::HighPass),
        other => Err(format!(
            "filter type {other} is not a Room EQ type (need PK, LSC, HSC, LP, or HP)"
        )),
    }
}

fn named_number(tokens: &[&str], name: &str) -> Option<f32> {
    tokens.windows(2).find_map(|pair| {
        if pair[0].eq_ignore_ascii_case(name) {
            pair[1]
                .trim_end_matches(|c: char| c.is_ascii_alphabetic())
                .parse()
                .ok()
        } else {
            None
        }
    })
}

/// Equalizer APO shelf slope S to Q. S = 1 is the steepest shelf.
fn slope_to_q(slope: Option<f32>) -> Option<f32> {
    let s = slope?;
    if !(s.is_finite() && s > 0.0) {
        return None;
    }
    Some((1.0 / ((1.0 / s - 1.0).max(0.0) + 2.0)).sqrt())
}

fn fit_filters_to_room_eq(filters: &[PresetFilter]) -> [RoomEqBandLive; 9] {
    if filters.len() == 9 && filters_fit_band_slots(filters) {
        return std::array::from_fn(|slot| band_from_filter(slot, filters[slot]));
    }
    let mut filters: Vec<PresetFilter> = if filters.len() > 9 {
        filters
            .iter()
            .copied()
            .filter(|filter| match filter.kind {
                PresetKind::LowPass | PresetKind::HighPass => true,
                _ => filter.gain_db.abs() >= TINY_GAIN_DB,
            })
            .collect()
    } else {
        filters.to_vec()
    };
    convert_surplus_types(&mut filters);
    while filters.len() > 9 {
        merge_closest_pair(&mut filters);
    }
    assign_bands(&filters)
}

fn filters_fit_band_slots(filters: &[PresetFilter]) -> bool {
    filters.iter().enumerate().all(|(slot, filter)| {
        matches!(
            (slot, filter.kind),
            (
                0,
                PresetKind::Peak
                    | PresetKind::LowShelf
                    | PresetKind::HighPass
                    | PresetKind::LowPass
            ) | (1..=6, PresetKind::Peak)
                | (
                    7 | 8,
                    PresetKind::Peak
                        | PresetKind::HighShelf
                        | PresetKind::LowPass
                        | PresetKind::HighPass
                )
        )
    })
}

fn convert_surplus_types(filters: &mut [PresetFilter]) {
    let mut low_shelves = 0;
    let mut high_shelves = 0;
    let mut pass_filters = 0;
    for filter in filters.iter_mut() {
        match filter.kind {
            PresetKind::LowShelf => {
                low_shelves += 1;
                if low_shelves > 1 {
                    filter.kind = PresetKind::Peak;
                }
            }
            PresetKind::HighShelf => {
                high_shelves += 1;
                if high_shelves > 2 {
                    filter.kind = PresetKind::Peak;
                }
            }
            PresetKind::LowPass | PresetKind::HighPass => {
                pass_filters += 1;
                if pass_filters > 3 {
                    filter.kind = PresetKind::Peak;
                }
            }
            PresetKind::Peak => {}
        }
    }
}

fn merge_closest_pair(filters: &mut Vec<PresetFilter>) {
    let mut best = None;
    for i in 0..filters.len() {
        for j in (i + 1)..filters.len() {
            let both_peak =
                filters[i].kind == PresetKind::Peak && filters[j].kind == PresetKind::Peak;
            let dist = (filters[i].freq.ln() - filters[j].freq.ln()).abs();
            let score = if both_peak { dist } else { dist + 10.0 };
            if best
                .map(|(_, _, best_score)| score < best_score)
                .unwrap_or(true)
            {
                best = Some((i, j, score));
            }
        }
    }
    let Some((i, j, _)) = best else {
        return;
    };
    let merged = merge_filters(filters[i], filters[j]);
    filters.remove(j);
    filters[i] = merged;
}

fn merge_filters(a: PresetFilter, b: PresetFilter) -> PresetFilter {
    let grid = log_grid();
    let target: Vec<f32> = grid
        .iter()
        .map(|&freq| filter_db(a, freq) + filter_db(b, freq))
        .collect();
    let mut best = PresetFilter {
        kind: PresetKind::Peak,
        freq: (a.freq * b.freq).sqrt(),
        gain_db: a.gain_db + b.gain_db,
        q: 1.0,
    };
    let mut best_err = f32::INFINITY;
    let mut candidates = vec![a.freq, b.freq, (a.freq * b.freq).sqrt()];
    candidates.extend(grid.iter().copied());
    for freq in candidates {
        for q_step in 4..=99 {
            let q = q_step as f32 / 10.0;
            let gain_db = interp_db(&grid, &target, freq).clamp(-20.0, 20.0);
            let candidate = PresetFilter {
                kind: PresetKind::Peak,
                freq,
                gain_db,
                q,
            };
            let err = mse(&grid, &target, candidate);
            if err < best_err {
                best_err = err;
                best = candidate;
            }
        }
    }
    best
}

fn assign_bands(filters: &[PresetFilter]) -> [RoomEqBandLive; 9] {
    let mut remaining: Vec<PresetFilter> = filters.to_vec();
    remaining.sort_by(|a, b| {
        a.freq
            .partial_cmp(&b.freq)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let mut bands = [identity_band(); 9];
    let mut used = [false; 9];

    if let Some(index) = remaining
        .iter()
        .position(|filter| filter.kind == PresetKind::LowShelf)
    {
        bands[0] = band_from_filter(0, remaining.remove(index));
        used[0] = true;
    } else if let Some(index) = remaining.iter().position(|filter| {
        matches!(filter.kind, PresetKind::HighPass | PresetKind::LowPass) && filter.freq < 1000.0
    }) {
        bands[0] = band_from_filter(0, remaining.remove(index));
        used[0] = true;
    }

    for slot in [8_usize, 7] {
        if let Some(index) = remaining
            .iter()
            .rposition(|filter| filter.kind == PresetKind::HighShelf)
        {
            bands[slot] = band_from_filter(slot, remaining.remove(index));
            used[slot] = true;
        }
    }
    for slot in [8_usize, 7, 0] {
        if used[slot] {
            continue;
        }
        if let Some(index) = remaining
            .iter()
            .rposition(|filter| matches!(filter.kind, PresetKind::HighPass | PresetKind::LowPass))
        {
            bands[slot] = band_from_filter(slot, remaining.remove(index));
            used[slot] = true;
        }
    }

    remaining.sort_by(|a, b| {
        a.freq
            .partial_cmp(&b.freq)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let mut next = remaining.into_iter();
    for slot in 0..9 {
        if used[slot] {
            continue;
        }
        if let Some(filter) = next.next() {
            bands[slot] = band_from_filter(slot, as_peak_if_needed(slot, filter));
        }
    }
    bands
}

fn as_peak_if_needed(slot: usize, mut filter: PresetFilter) -> PresetFilter {
    let allowed = match slot {
        0 => matches!(
            filter.kind,
            PresetKind::Peak | PresetKind::LowShelf | PresetKind::HighPass | PresetKind::LowPass
        ),
        7 | 8 => matches!(
            filter.kind,
            PresetKind::Peak | PresetKind::HighShelf | PresetKind::LowPass | PresetKind::HighPass
        ),
        _ => filter.kind == PresetKind::Peak,
    };
    if !allowed {
        filter.kind = PresetKind::Peak;
    }
    filter
}

fn identity_band() -> RoomEqBandLive {
    RoomEqBandLive {
        kind: 0,
        gain_db: 0.0,
        freq: 1000,
        q: 0.7,
    }
}

fn band_from_filter(slot: usize, filter: PresetFilter) -> RoomEqBandLive {
    let kind = match (slot, filter.kind) {
        (0, PresetKind::LowShelf) => 1,
        (0, PresetKind::HighPass) => 2,
        (0, PresetKind::LowPass) => 3,
        (7 | 8, PresetKind::HighShelf) => 1,
        (7 | 8, PresetKind::LowPass) => 2,
        (7 | 8, PresetKind::HighPass) => 3,
        _ => 0,
    };
    RoomEqBandLive {
        kind,
        gain_db: filter.gain_db,
        freq: filter.freq.round() as i16,
        q: filter.q,
    }
}

fn log_grid() -> [f32; GRID] {
    std::array::from_fn(|i| {
        let t = i as f32 / (GRID - 1) as f32;
        20.0 * (1000.0_f32).powf(t)
    })
}

fn interp_db(grid: &[f32; GRID], values: &[f32], freq: f32) -> f32 {
    if freq <= grid[0] {
        return values[0];
    }
    if freq >= grid[GRID - 1] {
        return values[GRID - 1];
    }
    for i in 1..GRID {
        if freq <= grid[i] {
            let t = (freq.ln() - grid[i - 1].ln()) / (grid[i].ln() - grid[i - 1].ln());
            return values[i - 1] + t * (values[i] - values[i - 1]);
        }
    }
    values[GRID - 1]
}

fn mse(grid: &[f32; GRID], target: &[f32], filter: PresetFilter) -> f32 {
    let mut sum = 0.0;
    for (i, &freq) in grid.iter().enumerate() {
        let err = target[i] - filter_db(filter, freq);
        sum += err * err;
    }
    sum / GRID as f32
}

fn filter_db(filter: PresetFilter, freq: f32) -> f32 {
    let f2 = f64::from(freq) * f64::from(freq);
    let power = magnitude_power(filter, f2);
    (10.0 * power.max(1e-12).log10()) as f32
}

fn magnitude_power(filter: PresetFilter, f2: f64) -> f64 {
    let f4 = f2 * f2;
    let f2f = f64::from(filter.freq) * f64::from(filter.freq);
    let f4f = f2f * f2f;
    let a = 10f64.powf(f64::from(filter.gain_db) / 40.0);
    let q = 1.0 / (f64::from(filter.q) * f64::from(filter.q));
    let (a0, a1, a2, b0, b1) = match filter.kind {
        PresetKind::Peak => (
            f4f,
            (q * a * a - 2.0) * f2f,
            1.0,
            f4f,
            (q / (a * a) - 2.0) * f2f,
        ),
        PresetKind::LowPass => (f4f, 0.0, 0.0, f4f, (q - 2.0) * f2f),
        PresetKind::HighPass => (0.0, 0.0, 1.0, f4f, (q - 2.0) * f2f),
        PresetKind::LowShelf => (
            a * a * f4f,
            a * (q - 2.0) * f2f,
            1.0,
            f4f / (a * a),
            (q - 2.0) / a * f2f,
        ),
        PresetKind::HighShelf => (
            a * a * f4f,
            a * a * a * (q - 2.0) * f2f,
            a * a * a * a,
            a * a * f4f,
            a * (q - 2.0) * f2f,
        ),
    };
    (a0 + a1 * f2 + a2 * f4) / (b0 + b1 * f2 + f4)
}

/// Combined curve of the original filters, for tests.
pub fn preset_curve_db(text: &str, freq: f32) -> Result<f32, String> {
    let filters = parse_parametric_eq_inner(text)?;
    Ok(filters.iter().map(|filter| filter_db(*filter, freq)).sum())
}

pub fn room_eq_curve_db(bands: &[RoomEqBandLive; 9], freq: f32) -> f32 {
    bands
        .iter()
        .enumerate()
        .map(|(slot, band)| {
            filter_db(
                PresetFilter {
                    kind: kind_from_band(slot, band.kind),
                    freq: f32::from(band.freq),
                    gain_db: band.gain_db,
                    q: band.q,
                },
                freq,
            )
        })
        .sum()
}

fn kind_from_band(slot: usize, kind: i16) -> PresetKind {
    match (slot, kind) {
        (0, 1) => PresetKind::LowShelf,
        (0, 2) => PresetKind::HighPass,
        (0, 3) => PresetKind::LowPass,
        (7 | 8, 1) => PresetKind::HighShelf,
        (7 | 8, 2) => PresetKind::LowPass,
        (7 | 8, 3) => PresetKind::HighPass,
        _ => PresetKind::Peak,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bind::{clamp_room_eq_channel, RoomEqBandLive, RoomEqChannelLive};

    const HD800: &str = "\
Preamp: -6.1 dB
Filter 1: ON LSC Fc 105 Hz Gain 6.4 dB Q 0.70
Filter 2: ON PK Fc 1928 Hz Gain 3.5 dB Q 1.28
Filter 3: ON PK Fc 176 Hz Gain -2.0 dB Q 0.58
Filter 4: ON PK Fc 5764 Hz Gain -7.8 dB Q 3.59
Filter 5: ON PK Fc 22 Hz Gain -0.4 dB Q 4.35
Filter 6: ON HSC Fc 10000 Hz Gain -4.2 dB Q 0.70
Filter 7: ON PK Fc 3534 Hz Gain 1.4 dB Q 5.71
Filter 8: ON PK Fc 3643 Hz Gain -0.3 dB Q 4.55
Filter 9: ON PK Fc 6708 Hz Gain 1.2 dB Q 6.00
Filter 10: ON PK Fc 1026 Hz Gain -0.2 dB Q 2.62
";

    const FIXED: &str = "\
Preamp: -7.5 dB
Filter 1: ON PK Fc 31 Hz Gain 6.6 dB Q 1.41
Filter 2: ON PK Fc 62 Hz Gain 4.6 dB Q 1.41
Filter 3: ON PK Fc 125 Hz Gain -0.4 dB Q 1.41
Filter 4: ON PK Fc 250 Hz Gain -1.9 dB Q 1.41
Filter 5: ON PK Fc 500 Hz Gain -0.1 dB Q 1.41
Filter 6: ON PK Fc 1000 Hz Gain -0.1 dB Q 1.41
Filter 7: ON PK Fc 2000 Hz Gain 3.9 dB Q 1.41
Filter 8: ON PK Fc 4000 Hz Gain -1.4 dB Q 1.41
Filter 9: ON PK Fc 8000 Hz Gain -2.7 dB Q 1.41
Filter 10: ON PK Fc 16000 Hz Gain -7.5 dB Q 1.41
";

    #[test]
    fn parses_autoeq_parametric_filters() {
        let filters = parse_parametric_eq(HD800).unwrap();
        assert_eq!(filters.len(), 10);
        assert_eq!(filters[0].kind, "Low Shelf");
        assert_eq!(filters[5].kind, "High Shelf");
        assert!((filters[0].freq - 105.0).abs() < 0.1);
        assert!((filters[0].gain_db - 6.4).abs() < 0.01);
        assert!((filters[0].q - 0.70).abs() < 0.01);
    }

    #[test]
    fn rejects_graphic_eq_and_csv() {
        let graphic = parse_parametric_eq("GraphicEQ: 20 0.0; 21 0.1").unwrap_err();
        assert!(graphic.contains("GraphicEQ"));
        let csv = parse_parametric_eq("frequency,raw\n20,1.0\n").unwrap_err();
        assert!(csv.contains("CSV") || csv.contains("parametric"));
    }

    #[test]
    fn ten_band_autoeq_fits_nine_room_eq_bands() {
        let current = RoomEqChannelLive {
            enabled: true,
            delay_s: 1.25,
            ..RoomEqChannelLive::default()
        };
        let loaded = apply_preset_text(HD800, &current).unwrap();
        assert!(loaded.enabled);
        assert!((loaded.delay_s - 1.25).abs() < 1e-6);
        assert_eq!(loaded.bands[0].kind, 1, "band 1 keeps the low shelf");
        assert!(
            loaded.bands[7].kind == 1 || loaded.bands[8].kind == 1,
            "high shelf lands on band 8 or 9"
        );
        for band in 1..7 {
            assert_eq!(loaded.bands[band].kind, 0);
        }
        let mut max_err = 0.0_f32;
        let mut sum = 0.0_f32;
        let grid = log_grid();
        for freq in grid {
            let err = (preset_curve_db(HD800, freq).unwrap()
                - room_eq_curve_db(&loaded.bands, freq))
            .abs();
            max_err = max_err.max(err);
            sum += err;
        }
        let mean = sum / GRID as f32;
        assert!(mean < 0.1, "mean curve error {mean}");
        assert!(max_err < 0.5, "max curve error {max_err}");
        assert!(
            loaded
                .bands
                .iter()
                .any(|band| (band.freq - 3534).abs() < 200 || (band.freq - 3643).abs() < 200),
            "merged peak should stay near 3.5 kHz, got {:?}",
            loaded.bands
        );
    }

    #[test]
    fn ten_peak_fixed_band_merges_to_nine() {
        let loaded = apply_preset_text(FIXED, &RoomEqChannelLive::default()).unwrap();
        assert!(!loaded.enabled);
        assert_eq!(loaded.delay_s, 0.0);
        for band in &loaded.bands {
            assert_eq!(band.kind, 0);
            assert!((20..=20000).contains(&band.freq));
            assert!((0.4..=9.9).contains(&band.q));
            assert!((-20.0..=20.0).contains(&band.gain_db));
        }
    }

    #[test]
    fn saved_nine_bands_load_back() {
        let mut current = RoomEqChannelLive {
            enabled: true,
            delay_s: 2.5,
            ..RoomEqChannelLive::default()
        };
        current.bands[0] = RoomEqBandLive {
            kind: 1,
            gain_db: 6.4,
            freq: 105,
            q: 0.7,
        };
        current.bands[1] = RoomEqBandLive {
            kind: 0,
            gain_db: -2.0,
            freq: 176,
            q: 0.6,
        };
        current.bands[2] = RoomEqBandLive {
            kind: 0,
            gain_db: 0.0,
            freq: 1000,
            q: 0.7,
        };
        current.bands[7] = RoomEqBandLive {
            kind: 0,
            gain_db: 1.2,
            freq: 6708,
            q: 6.0,
        };
        current.bands[8] = RoomEqBandLive {
            kind: 1,
            gain_db: -4.2,
            freq: 10000,
            q: 0.7,
        };
        let current = clamp_room_eq_channel(current);
        let text = format_preset_text(&current);
        assert!(!text.to_ascii_lowercase().contains("preamp"));
        assert!(!text.to_ascii_lowercase().contains("delay"));
        assert_eq!(text.lines().count(), 9);
        assert!(text.contains("Filter 1: ON LSC Fc 105 Hz Gain 6.4 dB Q 0.70"));
        assert!(text.contains("Filter 9: ON HSC Fc 10000 Hz Gain -4.2 dB Q 0.70"));
        let loaded = apply_preset_text(&text, &current).unwrap();
        assert!(loaded.enabled);
        assert!((loaded.delay_s - 2.5).abs() < 1e-6);
        assert_eq!(loaded.bands, current.bands);
    }

    #[test]
    fn nine_or_fewer_filters_keep_their_values() {
        let text = "\
Filter 1: ON PK Fc 100 Hz Gain 3.0 dB Q 1.00
Filter 2: ON PK Fc 1000 Hz Gain -2.0 dB Q 2.00
";
        let loaded = apply_preset_text(text, &RoomEqChannelLive::default()).unwrap();
        assert_eq!(loaded.bands[0].freq, 100);
        assert!((loaded.bands[0].gain_db - 3.0).abs() < 0.01);
        assert_eq!(loaded.bands[1].freq, 1000);
        assert!((loaded.bands[1].gain_db + 2.0).abs() < 0.01);
        assert!((loaded.bands[2].gain_db).abs() < 0.01);
    }
}

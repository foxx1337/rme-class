//! Text dump of a typed UCX II snapshot.

use crate::map::{INPUTS, OUTPUTS, SOURCES};
use crate::mix::MixSend;
use crate::state::UcxiiState;

fn db(v: f32) -> String {
    if v.is_infinite() && v.is_sign_negative() {
        "-inf".into()
    } else {
        format!("{v:.1}")
    }
}

fn mix_line(out: usize, src: usize, send: MixSend) -> String {
    let source = if src < INPUTS {
        format!("in {}", src + 1)
    } else {
        format!("pb {}", src - INPUTS + 1)
    };
    format!(
        "  out {:>2} <- {source:<6}  {:>6} dB  pan {:>4}  width {:>4}",
        out + 1,
        db(send.db),
        send.pan,
        send.width
    )
}

/// Format channel strips, mix sends, and globals from a typed snapshot.
pub fn format_snapshot(state: &UcxiiState) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "connected: {}  registers: {}\n",
        state.connected,
        state.registers.len()
    ));
    out.push_str("globals:\n");
    out.push_str(&format!(
        "  clock: {}  sample_rate: {} Hz\n",
        state.globals.clock_source_name.unwrap_or("?"),
        state.globals.sample_rate
    ));
    out.push_str(&format!(
        "  reverb: {} type {}  echo: {} type {}\n",
        state.globals.reverb,
        state.globals.reverb_type,
        state.globals.echo,
        state.globals.echo_type
    ));
    out.push_str(&format!(
        "  control room: {}  mono: {}  mute enable: {}  dim: {}  dim reduction: {:.1} dB  recall: {:.1} dB\n",
        state.globals.control_room_main_out_name.unwrap_or("?"),
        state.globals.control_room_main_mono,
        state.globals.control_room_mute_enable,
        state.globals.control_room_dim,
        state.globals.control_room_dim_reduction_db,
        state.globals.control_room_recall_volume_db
    ));

    out.push_str("inputs:\n");
    for ch in &state.inputs {
        out.push_str(&format!(
            "  {:>2} {:<12} mute={} stereo={} gain={} 48v={} ref={} hi-z={}\n",
            ch.index + 1,
            ch.name,
            ch.mute,
            ch.stereo,
            ch.gain_db
                .map(|g| format!("{g:.1} dB"))
                .unwrap_or_else(|| "-".into()),
            ch.phantom_48v
                .map(|v| v.to_string())
                .unwrap_or_else(|| "-".into()),
            ch.reflevel_name.unwrap_or("-"),
            ch.hi_z.map(|v| v.to_string()).unwrap_or_else(|| "-".into()),
        ));
    }

    out.push_str("playbacks:\n");
    for ch in &state.playbacks {
        out.push_str(&format!(
            "  {:>2} mute={} stereo={} width={}\n",
            ch.index + 1,
            ch.mute,
            ch.stereo,
            ch.width
        ));
    }

    out.push_str("outputs:\n");
    for ch in &state.outputs {
        out.push_str(&format!(
            "  {:>2} {:<12} mute={} stereo={} vol={} dB pan={} ref={}\n",
            ch.index + 1,
            ch.name,
            ch.mute,
            ch.stereo,
            db(ch.volume_db),
            ch.pan,
            ch.reflevel_name.unwrap_or("-"),
        ));
    }

    out.push_str("mix:\n");
    for o in 0..OUTPUTS {
        for s in 0..SOURCES {
            out.push_str(&mix_line(o, s, state.mix_sends[o][s]));
            out.push('\n');
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map::{ctl_to_reg, Control, Target};

    #[test]
    fn format_snapshot_includes_strips_mix_and_globals() {
        let mut state = UcxiiState::new();
        state.connected = true;
        let gain = ctl_to_reg(Control::InputGain, Target::Input(0)).unwrap();
        state.apply_register(gain, 120);
        let clock = ctl_to_reg(Control::ClockSamplerate, Target::Global).unwrap();
        state.apply_register(clock, 2);
        let text = format_snapshot(&state);
        assert!(text.contains("inputs:"));
        assert!(text.contains("Mic/Line 1"));
        assert!(text.contains("12.0 dB"));
        assert!(text.contains("outputs:"));
        assert!(text.contains("playbacks:"));
        assert!(text.contains("mix:"));
        assert!(text.contains("globals:"));
        assert!(text.contains("48000 Hz"));
        assert!(text.contains("out  1 <- in 1"));
    }
}

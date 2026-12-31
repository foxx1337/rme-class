//! Map crate snapshots onto approved strip controls and write edits back.

use rme_ucxii::{
    ChannelFx, Control, DurecCommand, MixSend, MixSource, Session, Target, UcxiiState, Value,
    INPUTS, OUTPUTS, SOURCES,
};

use crate::config::{
    MixerConfig, SavedRoomEq, SavedRoomEqBand, SavedRoomEqChannel, SavedRouting, SavedSend,
};
use crate::db::{VolumeScale, MIX_NEG_INF_DB};
use crate::live::{DynamicsValues, EqValues, SettingsValues, StripLive};
use crate::settings::clamp_crossfeed;
use crate::strip::StripCategory;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowKind {
    Input,
    Playback,
    Output,
}

impl RowKind {
    pub fn pair_count(self) -> usize {
        10
    }

    pub fn channel_base(self, pair: usize) -> usize {
        pair * 2
    }
}

pub fn category_for(row: RowKind, pair: usize) -> StripCategory {
    let index = pair * 2;
    match row {
        RowKind::Input => StripCategory::for_input(index),
        RowKind::Playback => StripCategory::Playback,
        RowKind::Output => StripCategory::for_output(index),
    }
}

pub fn pair_names(row: RowKind, pair: usize, snap: Option<&UcxiiState>) -> (String, String) {
    let left = pair * 2;
    let right = left + 1;
    match row {
        RowKind::Input => (
            channel_name(snap.map(|s| s.inputs[left].name.as_str()), || {
                rme_ucxii::input_info(left)
                    .map(|info| info.name.to_string())
                    .unwrap_or_else(|_| format!("In {}", left + 1))
            }),
            channel_name(snap.map(|s| s.inputs[right].name.as_str()), || {
                rme_ucxii::input_info(right)
                    .map(|info| info.name.to_string())
                    .unwrap_or_else(|_| format!("In {}", right + 1))
            }),
        ),
        RowKind::Playback | RowKind::Output => (
            channel_name(snap.map(|s| s.outputs[left].name.as_str()), || {
                rme_ucxii::output_info(left)
                    .map(|info| info.name.to_string())
                    .unwrap_or_else(|_| format!("Out {}", left + 1))
            }),
            channel_name(snap.map(|s| s.outputs[right].name.as_str()), || {
                rme_ucxii::output_info(right)
                    .map(|info| info.name.to_string())
                    .unwrap_or_else(|_| format!("Out {}", right + 1))
            }),
        ),
    }
}

fn channel_name(live: Option<&str>, fallback: impl FnOnce() -> String) -> String {
    match live {
        Some(name) if !name.is_empty() => name.to_string(),
        _ => fallback(),
    }
}

pub fn live_from_snapshot(
    row: RowKind,
    pair: usize,
    snap: &UcxiiState,
    config: &MixerConfig,
) -> StripLive {
    let left = pair * 2;
    let right = left + 1;
    let submix = config.submix.min((OUTPUTS - 1) as u8);
    let mut live = StripLive::default();
    match row {
        RowKind::Input => {
            let a = &snap.inputs[left];
            let b = &snap.inputs[right];
            let send_l = snap.mix_send(submix, MixSource::Input(left as u8));
            let send_r = snap.mix_send(submix, MixSource::Input(right as u8));
            live.stereo = a.stereo;
            live.mute_l = a.mute;
            live.mute_r = b.mute;
            live.solo_l = config.input_solo[left];
            live.solo_r = config.input_solo[right];
            live.left_db = if a.stereo { send_l.db } else { send_l.db };
            live.right_db = send_r.db;
            live.balance = send_l.pan;
            live.peak_l = snap.input_meters[left].peak_db;
            live.peak_r = snap.input_meters[right].peak_db;
            let width = mix_width(
                snap,
                submix,
                MixSource::Input(left as u8),
                a.stereo,
                a.width,
            );
            live.settings_stereo = input_settings(a, b, width);
            live.settings_l = input_settings(a, a, a.width);
            live.settings_r = input_settings(b, b, b.width);
            live.eq_stereo = eq_from_fx(&a.fx);
            live.eq_l = eq_from_fx(&a.fx);
            live.eq_r = eq_from_fx(&b.fx);
            live.dynamics_stereo = dynamics_from_fx(&a.fx);
            live.dynamics_l = dynamics_from_fx(&a.fx);
            live.dynamics_r = dynamics_from_fx(&b.fx);
        }
        RowKind::Playback => {
            let a = &snap.playbacks[left];
            let b = &snap.playbacks[right];
            let send_l = snap.mix_send(submix, MixSource::Playback(left as u8));
            let send_r = snap.mix_send(submix, MixSource::Playback(right as u8));
            live.stereo = config.playback_stereo[pair];
            live.mute_l = a.mute || config.playback_mute[left];
            live.mute_r = b.mute || config.playback_mute[right];
            live.solo_l = config.playback_solo[left];
            live.solo_r = config.playback_solo[right];
            live.left_db = send_l.db;
            live.right_db = send_r.db;
            live.balance = send_l.pan;
            live.peak_l = snap.playback_meters[left].peak_db;
            live.peak_r = snap.playback_meters[right].peak_db;
            let stereo = config.playback_stereo[pair];
            let width = mix_width(
                snap,
                submix,
                MixSource::Playback(left as u8),
                stereo,
                a.width,
            );
            live.settings_stereo = playback_settings(a, b, width);
            live.settings_l = playback_settings(a, a, a.width);
            live.settings_r = playback_settings(b, b, b.width);
        }
        RowKind::Output => {
            let a = &snap.outputs[left];
            let b = &snap.outputs[right];
            live.stereo = a.stereo;
            live.mute_l = a.mute || config.output_mute[left];
            live.mute_r = b.mute || config.output_mute[right];
            live.solo_l = config.output_solo[left];
            live.solo_r = config.output_solo[right];
            live.left_db = output_fader_db(live.mute_l, a.volume_db, config.output_unmute_db[left]);
            live.right_db =
                output_fader_db(live.mute_r, b.volume_db, config.output_unmute_db[right]);
            live.balance = a.pan;
            live.pan_l = a.pan;
            live.pan_r = b.pan;
            live.peak_l = snap.output_meters[left].peak_db;
            live.peak_r = snap.output_meters[right].peak_db;
            live.settings_stereo = output_settings(a, b);
            live.settings_l = output_settings(a, a);
            live.settings_r = output_settings(b, b);
            live.eq_stereo = eq_from_fx(&a.fx);
            live.eq_l = eq_from_fx(&a.fx);
            live.eq_r = eq_from_fx(&b.fx);
            live.dynamics_stereo = dynamics_from_fx(&a.fx);
            live.dynamics_l = dynamics_from_fx(&a.fx);
            live.dynamics_r = dynamics_from_fx(&b.fx);
        }
    }
    live
}

/// Paint strips from `ui.toml` before the card dump arrives.
pub fn live_from_config(row: RowKind, pair: usize, config: &MixerConfig) -> StripLive {
    let left = pair * 2;
    let right = left + 1;
    let submix = config.submix.min((OUTPUTS - 1) as u8) as usize;
    let mut live = StripLive {
        stereo: match row {
            RowKind::Input => config.input_stereo[pair],
            RowKind::Playback => config.playback_stereo[pair],
            RowKind::Output => config.output_stereo[pair],
        },
        ..StripLive::default()
    };
    match row {
        RowKind::Input => {
            live.solo_l = config.input_solo[left];
            live.solo_r = config.input_solo[right];
            apply_saved_send(
                &mut live,
                config
                    .routing
                    .as_ref()
                    .and_then(|routing| routing.input_sends()),
                submix,
                left,
                right,
            );
        }
        RowKind::Playback => {
            live.mute_l = config.playback_mute[left];
            live.mute_r = config.playback_mute[right];
            live.solo_l = config.playback_solo[left];
            live.solo_r = config.playback_solo[right];
            apply_saved_send(
                &mut live,
                config
                    .routing
                    .as_ref()
                    .and_then(|routing| routing.playback_sends()),
                submix,
                left,
                right,
            );
            live.settings_stereo = playback_settings_from_config(config, left, right);
            live.settings_l = playback_settings_from_config(config, left, left);
            live.settings_r = playback_settings_from_config(config, right, right);
        }
        RowKind::Output => {
            live.mute_l = config.output_mute[left];
            live.mute_r = config.output_mute[right];
            live.solo_l = config.output_solo[left];
            live.solo_r = config.output_solo[right];
            live.left_db = if live.mute_l {
                MIX_NEG_INF_DB
            } else {
                config.output_unmute_db[left]
            };
            live.right_db = if live.mute_r {
                MIX_NEG_INF_DB
            } else {
                config.output_unmute_db[right]
            };
        }
    }
    live
}

/// The card does not return playback mix. Keep the saved send on the faders.
pub fn keep_saved_playback_mix(live: &mut StripLive, pair: usize, config: &MixerConfig) {
    let left = pair * 2;
    let right = left + 1;
    let submix = config.submix.min((OUTPUTS - 1) as u8) as usize;
    apply_saved_send(
        live,
        config
            .routing
            .as_ref()
            .and_then(|routing| routing.playback_sends()),
        submix,
        left,
        right,
    );
}

fn apply_saved_send(
    live: &mut StripLive,
    table: Option<&[Vec<crate::config::SavedSend>]>,
    submix: usize,
    left: usize,
    right: usize,
) {
    let Some(table) = table else {
        return;
    };
    live.left_db = table[submix][left].db;
    live.right_db = table[submix][right].db;
    live.balance = table[submix][left].pan;
}

fn playback_settings_from_config(
    config: &MixerConfig,
    left: usize,
    right: usize,
) -> SettingsValues {
    SettingsValues {
        fx_db: config.playback_fx_db[left],
        phase_l: config.playback_phase[left],
        phase_r: config.playback_phase[right],
        ms_proc: config.playback_ms_proc[left / 2],
        ..SettingsValues::default()
    }
}

fn input_settings(
    left: &rme_ucxii::InputStrip,
    right: &rme_ucxii::InputStrip,
    width: i16,
) -> SettingsValues {
    SettingsValues {
        phantom_48v: left.phantom_48v.unwrap_or(false),
        hi_z: left.hi_z.unwrap_or(false),
        autoset: left.autoset.unwrap_or(false),
        ms_proc: left.ms_proc,
        phase_l: left.phase,
        phase_r: right.phase,
        reflevel: left.reflevel.unwrap_or(0).max(0) as usize,
        width,
        gain_db: left.gain_db.unwrap_or(0.0),
        fx_db: left.fx_send_db,
        ..SettingsValues::default()
    }
}

fn playback_settings(
    left: &rme_ucxii::PlaybackStrip,
    right: &rme_ucxii::PlaybackStrip,
    width: i16,
) -> SettingsValues {
    SettingsValues {
        width,
        fx_db: if left.fx_send_db.is_finite() {
            left.fx_send_db
        } else {
            f32::NEG_INFINITY
        },
        phase_l: left.phase,
        phase_r: right.phase,
        ms_proc: left.ms_proc,
        ..SettingsValues::default()
    }
}

fn output_settings(
    left: &rme_ucxii::OutputStrip,
    right: &rme_ucxii::OutputStrip,
) -> SettingsValues {
    SettingsValues {
        phase_l: left.phase,
        phase_r: right.phase,
        reflevel: left.reflevel.unwrap_or(0).max(0) as usize,
        crossfeed: clamp_crossfeed(left.crossfeed),
        fx_db: left.fx_return_db,
        volume_cal_db: left.volume_cal_db,
        ..SettingsValues::default()
    }
}

/// Width shown on a stereo Input or Playback strip for the selected Submix.
/// Recovered from the mix cells when the send is audible; otherwise the source width.
fn mix_width(snap: &UcxiiState, submix: u8, source: MixSource, stereo: bool, fallback: i16) -> i16 {
    if !stereo {
        return fallback;
    }
    let send = snap.mix_send(submix, source);
    if send.db.is_finite() {
        send.width
    } else {
        fallback
    }
}

fn submix_is_stereo(snap: Option<&UcxiiState>, config: &MixerConfig) -> bool {
    let out = config.submix.min((OUTPUTS - 1) as u8) as usize;
    if let Some(snap) = snap {
        snap.mix.output_stereo[out] || snap.outputs[out].stereo
    } else {
        config.output_stereo[out / 2]
    }
}

fn eq_from_fx(fx: &ChannelFx) -> EqValues {
    EqValues {
        eq: fx.eq,
        band_type: [
            fx.eq_band1_type.max(0) as usize,
            0,
            fx.eq_band3_type.max(0) as usize,
        ],
        gain_db: [
            fx.eq_band1_gain_db,
            fx.eq_band2_gain_db,
            fx.eq_band3_gain_db,
        ],
        freq: [
            fx.eq_band1_freq as f32,
            fx.eq_band2_freq as f32,
            fx.eq_band3_freq as f32,
        ],
        q: [fx.eq_band1_q, fx.eq_band2_q, fx.eq_band3_q],
        lowcut: fx.lowcut,
        lowcut_slope: fx.lowcut_slope.max(0) as usize,
        lowcut_freq: fx.lowcut_freq,
    }
}

fn dynamics_from_fx(fx: &ChannelFx) -> DynamicsValues {
    DynamicsValues {
        dynamics: fx.dynamics,
        autolevel: fx.autolevel,
        gain_db: fx.dynamics_gain_db,
        attack: fx.dynamics_attack as f32,
        release: fx.dynamics_release as f32,
        comp_thres_db: fx.dynamics_comp_thres_db,
        comp_ratio: fx.dynamics_comp_ratio,
        exp_thres_db: fx.dynamics_exp_thres_db,
        exp_ratio: fx.dynamics_exp_ratio,
        max_gain_db: fx.autolevel_max_gain_db,
        headroom_db: fx.autolevel_headroom_db,
        rise_time: fx.autolevel_rise_time,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum WriteOp {
    Set {
        ctl: Control,
        target: Target,
        value: Value,
    },
    Mix {
        output: u8,
        source: MixSource,
        send: MixSend,
    },
    Stereo {
        output_bus: bool,
        pair: u8,
        stereo: bool,
    },
    Durec(DurecCommand),
}

pub fn writes_for_edit(
    row: RowKind,
    pair: usize,
    before: &StripLive,
    after: &StripLive,
    snap: Option<&UcxiiState>,
    config: &mut MixerConfig,
) -> Vec<WriteOp> {
    let left = (pair * 2) as u8;
    let right = left + 1;
    let mut writes = Vec::new();
    match row {
        RowKind::Input => {
            if before.stereo != after.stereo {
                writes.push(WriteOp::Stereo {
                    output_bus: false,
                    pair: left,
                    stereo: after.stereo,
                });
                config.input_stereo[pair] = after.stereo;
            }
            push_mute_solo_input(left, before, after, config, &mut writes);
            push_mix_faders(
                config.submix,
                MixSource::Input(left),
                MixSource::Input(right),
                before,
                after,
                snap,
                &mut writes,
            );
            push_mix_width(
                config.submix,
                MixSource::Input(left),
                before,
                after,
                submix_is_stereo(snap, config),
                &mut writes,
            );
            push_input_settings(left, right, before, after, &mut writes);
            push_fx(
                Target::Input(left),
                Target::Input(right),
                before,
                after,
                &mut writes,
            );
        }
        RowKind::Playback => {
            if before.stereo != after.stereo {
                writes.push(WriteOp::Set {
                    ctl: Control::InputStereo,
                    target: Target::Playback(left),
                    value: Value::Bool(after.stereo),
                });
                config.playback_stereo[pair] = after.stereo;
            }
            push_mute_solo_playback(left, before, after, config, &mut writes);
            push_mix_faders(
                config.submix,
                MixSource::Playback(left),
                MixSource::Playback(right),
                before,
                after,
                snap,
                &mut writes,
            );
            push_mix_width(
                config.submix,
                MixSource::Playback(left),
                before,
                after,
                submix_is_stereo(snap, config),
                &mut writes,
            );
            push_playback_settings(left, right, before, after, config, &mut writes);
        }
        RowKind::Output => {
            if before.stereo != after.stereo {
                writes.push(WriteOp::Stereo {
                    output_bus: true,
                    pair: left,
                    stereo: after.stereo,
                });
                config.output_stereo[pair] = after.stereo;
            }
            push_output_mute_solo(left, before, after, config, &mut writes);
            if after.stereo {
                if before.left_db != after.left_db {
                    push_output_fader(
                        left,
                        right,
                        true,
                        after.mute_l,
                        after.left_db,
                        config,
                        &mut writes,
                    );
                }
                if before.pan_l != after.pan_l {
                    writes.push(set_i32(
                        Control::OutputPan,
                        Target::Output(left),
                        after.pan_l,
                    ));
                    writes.push(set_i32(
                        Control::OutputPan,
                        Target::Output(right),
                        after.pan_l,
                    ));
                }
            } else {
                if before.left_db != after.left_db {
                    push_output_fader(
                        left,
                        right,
                        false,
                        after.mute_l,
                        after.left_db,
                        config,
                        &mut writes,
                    );
                }
                if before.right_db != after.right_db {
                    push_output_fader(
                        right,
                        right,
                        false,
                        after.mute_r,
                        after.right_db,
                        config,
                        &mut writes,
                    );
                }
                if before.pan_l != after.pan_l {
                    writes.push(set_i32(
                        Control::OutputPan,
                        Target::Output(left),
                        after.pan_l,
                    ));
                }
                if before.pan_r != after.pan_r {
                    writes.push(set_i32(
                        Control::OutputPan,
                        Target::Output(right),
                        after.pan_r,
                    ));
                }
            }
            push_output_settings(left, right, before, after, &mut writes);
            push_fx(
                Target::Output(left),
                Target::Output(right),
                before,
                after,
                &mut writes,
            );
        }
    }
    writes
}

fn push_mute_solo_input(
    left: u8,
    before: &StripLive,
    after: &StripLive,
    config: &mut MixerConfig,
    writes: &mut Vec<WriteOp>,
) {
    let right = left + 1;
    if before.mute_l != after.mute_l {
        writes.push(set_bool(
            Control::InputMute,
            Target::Input(left),
            after.mute_l,
        ));
    }
    if !after.stereo && before.mute_r != after.mute_r {
        writes.push(set_bool(
            Control::InputMute,
            Target::Input(right),
            after.mute_r,
        ));
    }
    config.input_solo[left as usize] = after.solo_l;
    config.input_solo[right as usize] = after.solo_r;
}

fn push_mute_solo_playback(
    left: u8,
    before: &StripLive,
    after: &StripLive,
    config: &mut MixerConfig,
    writes: &mut Vec<WriteOp>,
) {
    let right = left + 1;
    if before.mute_l != after.mute_l {
        writes.push(set_bool(
            Control::InputMute,
            Target::Playback(left),
            after.mute_l,
        ));
        if after.stereo {
            writes.push(set_bool(
                Control::InputMute,
                Target::Playback(right),
                after.mute_l,
            ));
        }
    }
    if !after.stereo && before.mute_r != after.mute_r {
        writes.push(set_bool(
            Control::InputMute,
            Target::Playback(right),
            after.mute_r,
        ));
    }
    config.playback_mute[left as usize] = after.mute_l;
    config.playback_mute[right as usize] = if after.stereo {
        after.mute_l
    } else {
        after.mute_r
    };
    config.playback_solo[left as usize] = after.solo_l;
    config.playback_solo[right as usize] = after.solo_r;
}

fn push_playback_settings(
    left: u8,
    right: u8,
    before: &StripLive,
    after: &StripLive,
    config: &mut MixerConfig,
    writes: &mut Vec<WriteOp>,
) {
    let (prev, next, target_r) = if after.stereo {
        (&before.settings_stereo, &after.settings_stereo, right)
    } else {
        (&before.settings_l, &after.settings_l, left)
    };
    write_playback_settings(left, target_r, prev, next, after.stereo, writes);
    if !after.stereo && before.settings_r != after.settings_r {
        write_playback_settings(
            right,
            right,
            &before.settings_r,
            &after.settings_r,
            false,
            writes,
        );
    }
    config.playback_fx_db[left as usize] = after.settings_l.fx_db;
    config.playback_fx_db[right as usize] = if after.stereo {
        after.settings_stereo.fx_db
    } else {
        after.settings_r.fx_db
    };
    config.playback_phase[left as usize] = if after.stereo {
        after.settings_stereo.phase_l
    } else {
        after.settings_l.phase_l
    };
    config.playback_phase[right as usize] = if after.stereo {
        after.settings_stereo.phase_r
    } else {
        after.settings_r.phase_l
    };
    config.playback_ms_proc[left as usize / 2] = if after.stereo {
        after.settings_stereo.ms_proc
    } else {
        false
    };
}

fn write_playback_settings(
    left: u8,
    right: u8,
    before: &SettingsValues,
    after: &SettingsValues,
    stereo: bool,
    writes: &mut Vec<WriteOp>,
) {
    if before.fx_db != after.fx_db {
        writes.push(set_f32(
            Control::InputFxSend,
            Target::Playback(left),
            after.fx_db,
        ));
        if stereo {
            writes.push(set_f32(
                Control::InputFxSend,
                Target::Playback(right),
                after.fx_db,
            ));
        }
    }
    if before.ms_proc != after.ms_proc {
        writes.push(set_bool(
            Control::InputMsProc,
            Target::Playback(left),
            after.ms_proc,
        ));
    }
    if before.phase_l != after.phase_l {
        writes.push(set_bool(
            Control::InputPhase,
            Target::Playback(left),
            after.phase_l,
        ));
    }
    if stereo && before.phase_r != after.phase_r {
        writes.push(set_bool(
            Control::InputPhase,
            Target::Playback(right),
            after.phase_r,
        ));
    }
}

fn push_output_mute_solo(
    left: u8,
    before: &StripLive,
    after: &StripLive,
    config: &mut MixerConfig,
    writes: &mut Vec<WriteOp>,
) {
    let right = left + 1;
    if before.mute_l != after.mute_l {
        apply_output_mute(
            left,
            after.stereo,
            after.mute_l,
            before.left_db,
            if after.stereo {
                before.left_db
            } else {
                before.right_db
            },
            config,
            writes,
        );
    }
    if !after.stereo && before.mute_r != after.mute_r {
        apply_output_mute(
            right,
            false,
            after.mute_r,
            before.right_db,
            before.right_db,
            config,
            writes,
        );
    }
    config.output_solo[left as usize] = after.solo_l;
    config.output_solo[right as usize] = after.solo_r;
}

/// Save the heard level, silence with output volume `-inf`, and keep the mute bit as a flag.
fn apply_output_mute(
    channel: u8,
    stereo: bool,
    mute: bool,
    left_db: f32,
    right_db: f32,
    config: &mut MixerConfig,
    writes: &mut Vec<WriteOp>,
) {
    let right = channel + 1;
    if mute {
        remember_output_unmute(config, channel, left_db);
        if stereo {
            remember_output_unmute(config, right, right_db);
        }
        writes.push(set_f32(
            Control::OutputVolume,
            Target::Output(channel),
            MIX_NEG_INF_DB,
        ));
        if stereo {
            writes.push(set_f32(
                Control::OutputVolume,
                Target::Output(right),
                MIX_NEG_INF_DB,
            ));
        }
    } else {
        writes.push(set_f32(
            Control::OutputVolume,
            Target::Output(channel),
            output_card_db(config.output_unmute_db[channel as usize]),
        ));
        if stereo {
            writes.push(set_f32(
                Control::OutputVolume,
                Target::Output(right),
                output_card_db(config.output_unmute_db[right as usize]),
            ));
        }
    }
    writes.push(set_bool(Control::OutputMute, Target::Output(channel), mute));
    if stereo {
        writes.push(set_bool(Control::OutputMute, Target::Output(right), mute));
    }
    config.output_mute[channel as usize] = mute;
    if stereo {
        config.output_mute[right as usize] = mute;
    }
}

fn push_output_fader(
    channel: u8,
    pair_right: u8,
    stereo: bool,
    muted: bool,
    db: f32,
    config: &mut MixerConfig,
    writes: &mut Vec<WriteOp>,
) {
    if muted {
        remember_output_unmute(config, channel, db);
        if stereo {
            remember_output_unmute(config, pair_right, db);
        }
        return;
    }
    writes.push(set_f32(
        Control::OutputVolume,
        Target::Output(channel),
        output_card_db(db),
    ));
    if stereo {
        writes.push(set_f32(
            Control::OutputVolume,
            Target::Output(pair_right),
            output_card_db(db),
        ));
    }
}

fn remember_output_unmute(config: &mut MixerConfig, channel: u8, db: f32) {
    let index = channel as usize;
    if index >= config.output_unmute_db.len() {
        return;
    }
    config.output_unmute_db[index] = output_card_db(db);
}

fn output_fader_db(muted: bool, card_db: f32, saved_db: f32) -> f32 {
    if muted && output_is_neg_inf(card_db) {
        saved_db
    } else {
        card_db
    }
}

fn output_card_db(db: f32) -> f32 {
    if output_is_neg_inf(db) {
        MIX_NEG_INF_DB
    } else {
        db
    }
}

fn output_is_neg_inf(db: f32) -> bool {
    VolumeScale::mixer().is_neg_inf(db)
}

fn push_mix_faders(
    output: u8,
    left_src: MixSource,
    right_src: MixSource,
    before: &StripLive,
    after: &StripLive,
    snap: Option<&UcxiiState>,
    writes: &mut Vec<WriteOp>,
) {
    let width_l = snap
        .map(|s| s.mix_send(output, left_src).width)
        .unwrap_or(after.settings_l.width);
    let width_r = snap
        .map(|s| s.mix_send(output, right_src).width)
        .unwrap_or(after.settings_r.width);
    if after.stereo {
        if before.left_db != after.left_db || before.balance != after.balance {
            writes.push(WriteOp::Mix {
                output,
                source: left_src,
                send: MixSend {
                    db: after.left_db,
                    pan: after.balance,
                    width: after.settings_stereo.width,
                },
            });
        }
    } else {
        if before.left_db != after.left_db {
            writes.push(WriteOp::Mix {
                output,
                source: left_src,
                send: MixSend {
                    db: after.left_db,
                    pan: 0,
                    width: width_l,
                },
            });
        }
        if before.right_db != after.right_db {
            writes.push(WriteOp::Mix {
                output,
                source: right_src,
                send: MixSend {
                    db: after.right_db,
                    pan: 0,
                    width: width_r,
                },
            });
        }
    }
}

fn push_mix_width(
    output: u8,
    source: MixSource,
    before: &StripLive,
    after: &StripLive,
    submix_stereo: bool,
    writes: &mut Vec<WriteOp>,
) {
    if !after.stereo || !submix_stereo {
        return;
    }
    if before.settings_stereo.width == after.settings_stereo.width {
        return;
    }
    writes.push(WriteOp::Mix {
        output,
        source,
        send: MixSend {
            db: after.left_db,
            pan: after.balance,
            width: after.settings_stereo.width,
        },
    });
}

fn push_input_settings(
    left: u8,
    right: u8,
    before: &StripLive,
    after: &StripLive,
    writes: &mut Vec<WriteOp>,
) {
    let (prev, next, target_r) = if after.stereo {
        (&before.settings_stereo, &after.settings_stereo, right)
    } else {
        (&before.settings_l, &after.settings_l, left)
    };
    write_input_settings(left, target_r, prev, next, after.stereo, writes);
    if !after.stereo && before.settings_r != after.settings_r {
        write_input_settings(
            right,
            right,
            &before.settings_r,
            &after.settings_r,
            false,
            writes,
        );
    }
}

fn write_input_settings(
    left: u8,
    right: u8,
    before: &SettingsValues,
    after: &SettingsValues,
    stereo: bool,
    writes: &mut Vec<WriteOp>,
) {
    if before.phantom_48v != after.phantom_48v {
        writes.push(set_bool(
            Control::Input48v,
            Target::Input(left),
            after.phantom_48v,
        ));
    }
    if before.hi_z != after.hi_z {
        writes.push(set_bool(Control::InputHiz, Target::Input(left), after.hi_z));
    }
    if before.autoset != after.autoset {
        writes.push(set_bool(
            Control::InputAutoset,
            Target::Input(left),
            after.autoset,
        ));
    }
    if before.gain_db != after.gain_db {
        writes.push(set_f32(
            Control::InputGain,
            Target::Input(left),
            after.gain_db,
        ));
        if stereo {
            writes.push(set_f32(
                Control::InputGain,
                Target::Input(right),
                after.gain_db,
            ));
        }
    }
    if before.fx_db != after.fx_db {
        writes.push(set_f32(
            Control::InputFxSend,
            Target::Input(left),
            after.fx_db,
        ));
        if stereo {
            writes.push(set_f32(
                Control::InputFxSend,
                Target::Input(right),
                after.fx_db,
            ));
        }
    }
    if before.reflevel != after.reflevel {
        writes.push(set_i32(
            Control::InputReflevel,
            Target::Input(left),
            after.reflevel as i16,
        ));
    }
    if before.ms_proc != after.ms_proc {
        writes.push(set_bool(
            Control::InputMsProc,
            Target::Input(left),
            after.ms_proc,
        ));
    }
    if before.phase_l != after.phase_l {
        writes.push(set_bool(
            Control::InputPhase,
            Target::Input(left),
            after.phase_l,
        ));
    }
    if stereo && before.phase_r != after.phase_r {
        writes.push(set_bool(
            Control::InputPhase,
            Target::Input(right),
            after.phase_r,
        ));
    }
}

fn push_output_settings(
    left: u8,
    right: u8,
    before: &StripLive,
    after: &StripLive,
    writes: &mut Vec<WriteOp>,
) {
    let (prev, next) = if after.stereo {
        (&before.settings_stereo, &after.settings_stereo)
    } else {
        (&before.settings_l, &after.settings_l)
    };
    write_output_settings(left, right, prev, next, after.stereo, writes);
    if !after.stereo && before.settings_r != after.settings_r {
        write_output_settings(
            right,
            right,
            &before.settings_r,
            &after.settings_r,
            false,
            writes,
        );
    }
}

fn write_output_settings(
    left: u8,
    right: u8,
    before: &SettingsValues,
    after: &SettingsValues,
    stereo: bool,
    writes: &mut Vec<WriteOp>,
) {
    if before.fx_db != after.fx_db {
        writes.push(set_f32(
            Control::OutputFxReturn,
            Target::Output(left),
            after.fx_db,
        ));
        if stereo {
            writes.push(set_f32(
                Control::OutputFxReturn,
                Target::Output(right),
                after.fx_db,
            ));
        }
    }
    if before.reflevel != after.reflevel {
        writes.push(set_i32(
            Control::OutputReflevel,
            Target::Output(left),
            after.reflevel as i16,
        ));
        if stereo {
            writes.push(set_i32(
                Control::OutputReflevel,
                Target::Output(right),
                after.reflevel as i16,
            ));
        }
    }
    if before.crossfeed != after.crossfeed {
        writes.push(set_i32(
            Control::OutputCrossfeed,
            Target::Output(left),
            after.crossfeed,
        ));
    }
    if before.volume_cal_db != after.volume_cal_db {
        writes.push(set_f32(
            Control::OutputVolumeCal,
            Target::Output(left),
            after.volume_cal_db,
        ));
    }
    if before.phase_l != after.phase_l {
        writes.push(set_bool(
            Control::OutputPhase,
            Target::Output(left),
            after.phase_l,
        ));
    }
    if stereo && before.phase_r != after.phase_r {
        writes.push(set_bool(
            Control::OutputPhase,
            Target::Output(right),
            after.phase_r,
        ));
    }
}

fn push_fx(
    left: Target,
    right: Target,
    before: &StripLive,
    after: &StripLive,
    writes: &mut Vec<WriteOp>,
) {
    if after.stereo {
        write_fx(
            left,
            &before.eq_stereo,
            &after.eq_stereo,
            &before.dynamics_stereo,
            &after.dynamics_stereo,
            writes,
        );
        write_fx(
            right,
            &before.eq_stereo,
            &after.eq_stereo,
            &before.dynamics_stereo,
            &after.dynamics_stereo,
            writes,
        );
    } else {
        write_fx(
            left,
            &before.eq_l,
            &after.eq_l,
            &before.dynamics_l,
            &after.dynamics_l,
            writes,
        );
        write_fx(
            right,
            &before.eq_r,
            &after.eq_r,
            &before.dynamics_r,
            &after.dynamics_r,
            writes,
        );
    }
}

fn write_fx(
    target: Target,
    eq_before: &EqValues,
    eq_after: &EqValues,
    dyn_before: &DynamicsValues,
    dyn_after: &DynamicsValues,
    writes: &mut Vec<WriteOp>,
) {
    if eq_before.eq != eq_after.eq {
        writes.push(set_bool(Control::Eq, target, eq_after.eq));
    }
    if eq_before.band_type[0] != eq_after.band_type[0] {
        writes.push(set_i32(
            Control::EqBand1Type,
            target,
            eq_after.band_type[0] as i16,
        ));
    }
    if eq_before.band_type[2] != eq_after.band_type[2] {
        writes.push(set_i32(
            Control::EqBand3Type,
            target,
            eq_after.band_type[2] as i16,
        ));
    }
    let gains = [
        Control::EqBand1Gain,
        Control::EqBand2Gain,
        Control::EqBand3Gain,
    ];
    let freqs = [
        Control::EqBand1Freq,
        Control::EqBand2Freq,
        Control::EqBand3Freq,
    ];
    let qs = [Control::EqBand1Q, Control::EqBand2Q, Control::EqBand3Q];
    for i in 0..3 {
        if eq_before.gain_db[i] != eq_after.gain_db[i] {
            writes.push(set_f32(gains[i], target, eq_after.gain_db[i]));
        }
        if eq_before.freq[i] != eq_after.freq[i] {
            writes.push(set_i32(freqs[i], target, eq_after.freq[i].round() as i16));
        }
        if eq_before.q[i] != eq_after.q[i] {
            writes.push(set_f32(qs[i], target, eq_after.q[i]));
        }
    }
    if eq_before.lowcut != eq_after.lowcut {
        writes.push(set_bool(Control::Lowcut, target, eq_after.lowcut));
    }
    if eq_before.lowcut_slope != eq_after.lowcut_slope {
        writes.push(set_i32(
            Control::LowcutSlope,
            target,
            eq_after.lowcut_slope as i16,
        ));
    }
    if eq_before.lowcut_freq != eq_after.lowcut_freq {
        writes.push(set_i32(Control::LowcutFreq, target, eq_after.lowcut_freq));
    }
    if dyn_before.dynamics != dyn_after.dynamics {
        writes.push(set_bool(Control::Dynamics, target, dyn_after.dynamics));
    }
    if dyn_before.autolevel != dyn_after.autolevel {
        writes.push(set_bool(Control::Autolevel, target, dyn_after.autolevel));
    }
    if dyn_before.gain_db != dyn_after.gain_db {
        writes.push(set_f32(Control::DynamicsGain, target, dyn_after.gain_db));
    }
    if dyn_before.attack != dyn_after.attack {
        writes.push(set_i32(
            Control::DynamicsAttack,
            target,
            dyn_after.attack.round() as i16,
        ));
    }
    if dyn_before.release != dyn_after.release {
        writes.push(set_i32(
            Control::DynamicsRelease,
            target,
            dyn_after.release.round() as i16,
        ));
    }
    if dyn_before.comp_thres_db != dyn_after.comp_thres_db {
        writes.push(set_f32(
            Control::DynamicsCompThres,
            target,
            dyn_after.comp_thres_db,
        ));
    }
    if dyn_before.comp_ratio != dyn_after.comp_ratio {
        writes.push(set_f32(
            Control::DynamicsCompRatio,
            target,
            dyn_after.comp_ratio,
        ));
    }
    if dyn_before.exp_thres_db != dyn_after.exp_thres_db {
        writes.push(set_f32(
            Control::DynamicsExpThres,
            target,
            dyn_after.exp_thres_db,
        ));
    }
    if dyn_before.exp_ratio != dyn_after.exp_ratio {
        writes.push(set_f32(
            Control::DynamicsExpRatio,
            target,
            dyn_after.exp_ratio,
        ));
    }
    if dyn_before.max_gain_db != dyn_after.max_gain_db {
        writes.push(set_f32(
            Control::AutolevelMaxGain,
            target,
            dyn_after.max_gain_db,
        ));
    }
    if dyn_before.headroom_db != dyn_after.headroom_db {
        writes.push(set_f32(
            Control::AutolevelHeadroom,
            target,
            dyn_after.headroom_db,
        ));
    }
    if dyn_before.rise_time != dyn_after.rise_time {
        writes.push(set_f32(
            Control::AutolevelRiseTime,
            target,
            dyn_after.rise_time,
        ));
    }
}

fn set_bool(ctl: Control, target: Target, value: bool) -> WriteOp {
    WriteOp::Set {
        ctl,
        target,
        value: Value::Bool(value),
    }
}

fn set_i32(ctl: Control, target: Target, value: i16) -> WriteOp {
    WriteOp::Set {
        ctl,
        target,
        value: Value::Int(value as i32),
    }
}

fn set_f32(ctl: Control, target: Target, value: f32) -> WriteOp {
    WriteOp::Set {
        ctl,
        target,
        value: Value::Float(value),
    }
}

/// Keep the latest write for each control. Older drag steps are dropped.
pub fn coalesce_writes(pending: &mut Vec<WriteOp>, incoming: Vec<WriteOp>) {
    for op in incoming {
        if let Some(index) = pending
            .iter()
            .position(|existing| same_write(existing, &op))
        {
            pending[index] = op;
        } else {
            pending.push(op);
        }
    }
}

fn same_write(left: &WriteOp, right: &WriteOp) -> bool {
    match (left, right) {
        (
            WriteOp::Set {
                ctl: left_ctl,
                target: left_target,
                ..
            },
            WriteOp::Set {
                ctl: right_ctl,
                target: right_target,
                ..
            },
        ) => left_ctl == right_ctl && left_target == right_target,
        (
            WriteOp::Mix {
                output: left_out,
                source: left_src,
                ..
            },
            WriteOp::Mix {
                output: right_out,
                source: right_src,
                ..
            },
        ) => left_out == right_out && left_src == right_src,
        (
            WriteOp::Stereo {
                output_bus: left_bus,
                pair: left_pair,
                ..
            },
            WriteOp::Stereo {
                output_bus: right_bus,
                pair: right_pair,
                ..
            },
        ) => left_bus == right_bus && left_pair == right_pair,
        (WriteOp::Durec(left), WriteOp::Durec(right)) => same_durec(*left, *right),
        _ => false,
    }
}

/// Capture mix sends from the local snapshot. Input mix can also come from the card dump.
pub fn capture_routing(
    snap: &UcxiiState,
    previous: Option<&SavedRouting>,
    capture_input: bool,
    capture_playback: bool,
) -> SavedRouting {
    let mut routing = previous.cloned().unwrap_or_default();
    if capture_input {
        routing.input = Some(send_table(snap, true));
    }
    if capture_playback {
        routing.playback = Some(send_table(snap, false));
    }
    routing
}

fn send_table(snap: &UcxiiState, inputs: bool) -> Vec<Vec<SavedSend>> {
    (0..OUTPUTS)
        .map(|out| {
            (0..INPUTS)
                .map(|ch| {
                    let source = if inputs {
                        MixSource::Input(ch as u8)
                    } else {
                        MixSource::Playback(ch as u8)
                    };
                    SavedSend::from_mix(snap.mix_send(out as u8, source))
                })
                .collect()
        })
        .collect()
}

/// Overlay mix writes onto the saved routing tables.
pub fn record_mix_writes(
    routing: &mut SavedRouting,
    snap: Option<&UcxiiState>,
    writes: &[WriteOp],
) {
    for write in writes {
        let WriteOp::Mix {
            output,
            source,
            send,
        } = write
        else {
            continue;
        };
        let saved = SavedSend::from_mix(*send);
        match source {
            MixSource::Input(_) => {
                let table = routing
                    .input
                    .get_or_insert_with(|| empty_or_snapshot(snap, true));
                store_send(table, snap, *output, *source, saved);
            }
            MixSource::Playback(_) => {
                let table = routing
                    .playback
                    .get_or_insert_with(|| empty_or_snapshot(snap, false));
                store_send(table, snap, *output, *source, saved);
            }
        }
    }
}

fn empty_or_snapshot(snap: Option<&UcxiiState>, inputs: bool) -> Vec<Vec<SavedSend>> {
    snap.map(|snap| send_table(snap, inputs))
        .unwrap_or_else(|| vec![vec![SavedSend::default(); INPUTS]; OUTPUTS])
}

fn store_send(
    table: &mut [Vec<SavedSend>],
    snap: Option<&UcxiiState>,
    output: u8,
    source: MixSource,
    send: SavedSend,
) {
    let mut out = output as usize;
    let mut src = source.index() % INPUTS;
    if let Some(snap) = snap {
        if snap.mix.output_stereo[out] && out & 1 == 1 {
            out -= 1;
        }
        let flags_src = source.index();
        if snap.sources.stereo[flags_src] && src & 1 == 1 {
            src -= 1;
        }
        if out < table.len() && src < table[out].len() {
            table[out][src] = send;
            if snap.sources.stereo[source.index() & !1] && src + 1 < table[out].len() {
                table[out][src + 1] = send;
            }
            if snap.mix.output_stereo[out] && out + 1 < table.len() {
                table[out + 1][src] = send;
                if snap.sources.stereo[source.index() & !1] && src + 1 < table[out + 1].len() {
                    table[out + 1][src + 1] = send;
                }
            }
        }
        return;
    }
    if out < table.len() && src < table[out].len() {
        table[out][src] = send;
    }
}

/// Restore playback stereo, phase, M/S, FX send, and mute. Mix routing is written separately.
pub fn apply_saved_playback(session: &Session, config: &MixerConfig) -> rme_ucxii::Result<()> {
    for pair in 0..10 {
        session.set(
            Control::InputStereo,
            Target::Playback((pair * 2) as u8),
            Value::Bool(config.playback_stereo[pair]),
        )?;
        session.set(
            Control::InputMsProc,
            Target::Playback((pair * 2) as u8),
            Value::Bool(config.playback_ms_proc[pair]),
        )?;
    }
    for ch in 0..20u8 {
        session.set(
            Control::InputPhase,
            Target::Playback(ch),
            Value::Bool(config.playback_phase[ch as usize]),
        )?;
        session.set(
            Control::InputFxSend,
            Target::Playback(ch),
            Value::Float(config.playback_fx_db[ch as usize]),
        )?;
    }
    if let Some(routing) = config.routing.as_ref() {
        apply_saved_routing(session, routing)?;
    }
    for ch in 0..20u8 {
        if config.playback_mute[ch as usize] {
            session.set(Control::InputMute, Target::Playback(ch), Value::Bool(true))?;
        }
    }
    Ok(())
}

/// Re-silence muted outputs after connect. Unmute still restores `output_unmute_db`.
pub fn apply_saved_output_mute(session: &Session, config: &MixerConfig) -> rme_ucxii::Result<()> {
    for ch in 0..20u8 {
        if config.output_mute[ch as usize] {
            session.set(
                Control::OutputVolume,
                Target::Output(ch),
                Value::Float(MIX_NEG_INF_DB),
            )?;
            session.set(Control::OutputMute, Target::Output(ch), Value::Bool(true))?;
        }
    }
    Ok(())
}

/// Write saved mix sends to the card. Missing tables are left untouched.
pub fn apply_saved_routing(session: &Session, routing: &SavedRouting) -> rme_ucxii::Result<()> {
    if let Some(table) = routing.input_sends() {
        apply_send_table(session, table, true)?;
    }
    if let Some(table) = routing.playback_sends() {
        apply_send_table(session, table, false)?;
    }
    Ok(())
}

fn apply_send_table(
    session: &Session,
    table: &[Vec<SavedSend>],
    inputs: bool,
) -> rme_ucxii::Result<()> {
    for (out, row) in table.iter().enumerate() {
        for (ch, send) in row.iter().enumerate() {
            let source = if inputs {
                MixSource::Input(ch as u8)
            } else {
                MixSource::Playback(ch as u8)
            };
            session.set_mix(out as u8, source, send.to_mix())?;
        }
    }
    Ok(())
}

impl SavedSend {
    fn from_mix(send: MixSend) -> Self {
        Self {
            db: send.db,
            pan: send.pan,
            width: send.width,
        }
    }

    fn to_mix(self) -> MixSend {
        MixSend {
            db: self.db,
            pan: self.pan,
            width: self.width,
        }
    }
}

/// Apply mix writes to the local snapshot before the card write.
pub fn apply_mix_writes_locally(snap: &mut UcxiiState, writes: &[WriteOp]) {
    apply_writes_locally(snap, writes);
}

/// Apply control and mix writes to the local snapshot before the card write.
pub fn apply_writes_locally(snap: &mut UcxiiState, writes: &[WriteOp]) {
    for write in writes {
        match write {
            WriteOp::Mix {
                output,
                source,
                send,
            } => apply_mix_write_locally(snap, *output, *source, *send),
            WriteOp::Set { ctl, target, value } => {
                apply_set_locally(snap, *ctl, *target, value);
            }
            WriteOp::Durec(cmd) => apply_durec_locally(snap, *cmd),
            WriteOp::Stereo {
                output_bus,
                pair,
                stereo,
            } => {
                if *output_bus {
                    let pair = (*pair as usize) & !1;
                    if pair + 1 < OUTPUTS {
                        snap.mix.output_stereo[pair] = *stereo;
                        snap.mix.output_stereo[pair + 1] = *stereo;
                    }
                }
            }
        }
    }
    snap.rebuild_ui();
}

fn apply_set_locally(snap: &mut UcxiiState, ctl: Control, target: Target, value: &Value) {
    match (ctl, target) {
        (Control::InputMute, Target::Playback(i)) if (i as usize) < OUTPUTS => {
            let mute = value.as_bool().unwrap_or(false);
            let mut src = INPUTS + i as usize;
            if snap.sources.stereo[src] && src & 1 == 1 {
                src -= 1;
            }
            snap.sources.mute[src] = mute;
            if snap.sources.stereo[src] && src + 1 < SOURCES {
                snap.sources.mute[src + 1] = mute;
            }
        }
        (Control::InputStereo, Target::Playback(i)) if (i as usize) < OUTPUTS => {
            let stereo = value.as_bool().unwrap_or(true);
            let pair = (i as usize) & !1;
            snap.sources.stereo[INPUTS + pair] = stereo;
            snap.sources.stereo[INPUTS + pair + 1] = stereo;
        }
        (Control::InputFxSend, Target::Playback(i)) if (i as usize) < OUTPUTS => {
            if let Ok(db) = value.as_f32() {
                snap.playbacks[i as usize].fx_send_db = db;
            }
        }
        (Control::InputPhase, Target::Playback(i)) if (i as usize) < OUTPUTS => {
            snap.sources.phase[INPUTS + i as usize] = value.as_bool().unwrap_or(false);
        }
        (Control::InputMsProc, Target::Playback(i)) if (i as usize) < OUTPUTS => {
            let on = value.as_bool().unwrap_or(false);
            let pair = (INPUTS + i as usize) & !1;
            snap.sources.ms_proc[pair] = on;
            if pair + 1 < SOURCES {
                snap.sources.ms_proc[pair + 1] = on;
            }
        }
        _ => {
            if let (Ok(reg), Ok(raw)) = (
                rme_ucxii::ctl_to_reg(ctl, target),
                rme_ucxii::encode_ui_value(ctl, target, value),
            ) {
                snap.registers.insert(reg, raw as i16);
                if is_room_eq(ctl) {
                    if let Some(read) = rme_ucxii::roomeq_read_reg(reg) {
                        snap.registers.insert(read, raw as i16);
                    }
                }
            }
        }
    }
}

fn apply_mix_write_locally(
    snap: &mut UcxiiState,
    output: u8,
    source: MixSource,
    mut send: MixSend,
) {
    if output as usize >= OUTPUTS {
        return;
    }
    let src = source.index();
    if src >= SOURCES {
        return;
    }
    send.pan = send.pan.clamp(-100, 100);
    send.width = send.width.clamp(-100, 100);
    let mut out = output as usize;
    let mut in_src = src;
    if snap.mix.output_stereo[out] && out & 1 == 1 {
        out -= 1;
    }
    if snap.sources.stereo[in_src] && in_src & 1 == 1 {
        in_src -= 1;
    }
    snap.sources.width[in_src] = send.width;
    if in_src + 1 < SOURCES {
        snap.sources.width[in_src + 1] = send.width;
    }
    let level = rme_ucxii::mix::Level {
        vol: rme_ucxii::mix::db_to_linear(send.db),
        pan: send.pan,
        width: send.width,
    };
    let flags = snap.sources.clone();
    rme_ucxii::mix::set_level(&mut snap.mix, &flags, out, in_src, true, &level);
    snap.rebuild_ui();
}

pub fn apply_write(session: &rme_ucxii::Session, op: &WriteOp) -> rme_ucxii::Result<()> {
    match op {
        WriteOp::Set { ctl, target, value } => session.set(*ctl, *target, value.clone()),
        WriteOp::Mix {
            output,
            source,
            send,
        } => session.set_mix(*output, *source, *send),
        WriteOp::Stereo {
            output_bus,
            pair,
            stereo,
        } => session.set_stereo(*output_bus, *pair, *stereo),
        WriteOp::Durec(cmd) => session.durec(*cmd),
    }
}

fn same_durec(left: DurecCommand, right: DurecCommand) -> bool {
    matches!(
        (left, right),
        (DurecCommand::Seek(_), DurecCommand::Seek(_))
            | (DurecCommand::Select(_), DurecCommand::Select(_))
            | (DurecCommand::PlayMode(_), DurecCommand::PlayMode(_))
    )
}

fn apply_durec_locally(snap: &mut UcxiiState, cmd: DurecCommand) {
    match cmd {
        DurecCommand::Select(index) => snap.durec.file = index as i16,
        DurecCommand::Seek(seconds) => snap.durec.time = seconds as i16,
        DurecCommand::Play
        | DurecCommand::Stop
        | DurecCommand::Record
        | DurecCommand::Delete(_)
        | DurecCommand::PlayMode(_) => {}
    }
}

/// Clock and hardware values shown in the right-hand panel.
#[derive(Clone, Debug, PartialEq)]
pub struct ClockHardwareLive {
    pub clock_source: i16,
    pub sample_rate: u32,
    pub wck_out: bool,
    pub wck_single: bool,
    pub wck_term: bool,
    pub optical_out: i16,
    pub spdif_out: i16,
    pub cc_mode: bool,
    pub cc_mix: i16,
    pub standalone_midi: bool,
    pub standalone_arc: i16,
    pub lock_keys: i16,
    pub remap_keys: bool,
}

impl Default for ClockHardwareLive {
    fn default() -> Self {
        Self {
            clock_source: 0,
            sample_rate: 0,
            wck_out: false,
            wck_single: false,
            wck_term: false,
            optical_out: 0,
            spdif_out: 0,
            cc_mode: false,
            cc_mix: 0,
            standalone_midi: false,
            standalone_arc: 0,
            lock_keys: 0,
            remap_keys: false,
        }
    }
}

impl ClockHardwareLive {
    /// Writable controls only. Sample rate and CC mode stay read-only.
    pub fn same_controls(&self, other: &Self) -> bool {
        self.clock_source == other.clock_source
            && self.wck_out == other.wck_out
            && self.wck_single == other.wck_single
            && self.wck_term == other.wck_term
            && self.optical_out == other.optical_out
            && self.spdif_out == other.spdif_out
            && self.cc_mix == other.cc_mix
            && self.standalone_midi == other.standalone_midi
            && self.standalone_arc == other.standalone_arc
            && self.lock_keys == other.lock_keys
            && self.remap_keys == other.remap_keys
    }
}

pub fn clock_hardware_from_snapshot(snap: &UcxiiState) -> ClockHardwareLive {
    ClockHardwareLive {
        clock_source: snap.globals.clock_source,
        sample_rate: snap.globals.sample_rate,
        wck_out: snap.globals.clock_wck_out,
        wck_single: snap.globals.clock_wck_single,
        wck_term: snap.globals.clock_wck_term,
        optical_out: snap.globals.optical_out,
        spdif_out: snap.globals.spdif_out,
        cc_mode: snap.globals.cc_mode,
        cc_mix: snap.globals.cc_mix,
        standalone_midi: snap.globals.standalone_midi,
        standalone_arc: snap.globals.standalone_arc,
        lock_keys: snap.globals.lock_keys,
        remap_keys: snap.globals.remap_keys,
    }
}

pub fn writes_for_clock_hardware(
    before: &ClockHardwareLive,
    after: &ClockHardwareLive,
) -> Vec<WriteOp> {
    let mut writes = Vec::new();
    push_global_enum(
        &mut writes,
        Control::ClockSource,
        before.clock_source,
        after.clock_source,
    );
    push_global_bool(
        &mut writes,
        Control::ClockWckOut,
        before.wck_out,
        after.wck_out,
    );
    push_global_bool(
        &mut writes,
        Control::ClockWckSingle,
        before.wck_single,
        after.wck_single,
    );
    push_global_bool(
        &mut writes,
        Control::ClockWckTerm,
        before.wck_term,
        after.wck_term,
    );
    push_global_enum(
        &mut writes,
        Control::HardwareOpticalOut,
        before.optical_out,
        after.optical_out,
    );
    push_global_enum(
        &mut writes,
        Control::HardwareSpdifOut,
        before.spdif_out,
        after.spdif_out,
    );
    push_global_enum(
        &mut writes,
        Control::HardwareCcMix,
        before.cc_mix,
        after.cc_mix,
    );
    push_global_bool(
        &mut writes,
        Control::HardwareStandaloneMidi,
        before.standalone_midi,
        after.standalone_midi,
    );
    push_global_enum(
        &mut writes,
        Control::HardwareStandaloneArc,
        before.standalone_arc,
        after.standalone_arc,
    );
    push_global_enum(
        &mut writes,
        Control::HardwareLockKeys,
        before.lock_keys,
        after.lock_keys,
    );
    push_global_bool(
        &mut writes,
        Control::HardwareRemapKeys,
        before.remap_keys,
        after.remap_keys,
    );
    writes
}

/// Reverb and echo values shown in the right-hand panel.
#[derive(Clone, Debug, PartialEq)]
pub struct ReverbEchoLive {
    pub reverb: bool,
    pub reverb_type: i16,
    pub predelay: i16,
    pub lowcut: i16,
    pub roomscale: f32,
    pub attack: i16,
    pub hold: i16,
    pub release: i16,
    pub highcut: i16,
    pub time: f32,
    pub highdamp: i16,
    pub smooth: i16,
    pub volume_db: f32,
    pub width: f32,
    pub echo: bool,
    pub echo_type: i16,
    pub delay: f32,
    pub feedback: i16,
    pub echo_highcut: i16,
    pub echo_volume_db: f32,
    pub echo_width: f32,
}

impl Default for ReverbEchoLive {
    fn default() -> Self {
        Self {
            reverb: false,
            reverb_type: 0,
            predelay: 0,
            lowcut: 20,
            roomscale: 0.50,
            attack: 5,
            hold: 5,
            release: 5,
            highcut: 20000,
            time: 0.1,
            highdamp: 20000,
            smooth: 0,
            volume_db: 0.0,
            width: 1.0,
            echo: false,
            echo_type: 0,
            delay: 0.0,
            feedback: 0,
            echo_highcut: 0,
            echo_volume_db: 0.0,
            echo_width: 1.0,
        }
    }
}

impl ReverbEchoLive {
    pub fn same_controls(&self, other: &Self) -> bool {
        self == other
    }

    /// GTK type-dependent sensitivity from `on_reverb_type_changed`.
    pub fn roomscale_enabled(&self) -> bool {
        self.reverb_type < 12
    }

    pub fn attack_enabled(&self) -> bool {
        self.reverb_type == 12
    }

    pub fn hold_enabled(&self) -> bool {
        self.reverb_type == 12 || self.reverb_type == 13
    }

    pub fn release_enabled(&self) -> bool {
        self.reverb_type == 12 || self.reverb_type == 13
    }

    pub fn time_enabled(&self) -> bool {
        self.reverb_type == 14
    }

    pub fn highdamp_enabled(&self) -> bool {
        self.reverb_type == 14
    }
}

pub fn reverb_echo_from_snapshot(snap: &UcxiiState) -> ReverbEchoLive {
    clamp_reverb_echo(ReverbEchoLive {
        reverb: snap.globals.reverb,
        reverb_type: snap.globals.reverb_type,
        predelay: snap.globals.reverb_predelay,
        lowcut: snap.globals.reverb_lowcut,
        roomscale: snap.globals.reverb_roomscale,
        attack: snap.globals.reverb_attack,
        hold: snap.globals.reverb_hold,
        release: snap.globals.reverb_release,
        highcut: snap.globals.reverb_highcut,
        time: snap.globals.reverb_time,
        highdamp: snap.globals.reverb_highdamp,
        smooth: snap.globals.reverb_smooth,
        volume_db: snap.globals.reverb_volume_db,
        width: snap.globals.reverb_width,
        echo: snap.globals.echo,
        echo_type: snap.globals.echo_type,
        delay: snap.globals.echo_delay,
        feedback: snap.globals.echo_feedback,
        echo_highcut: snap.globals.echo_highcut,
        echo_volume_db: snap.globals.echo_volume_db,
        echo_width: snap.globals.echo_width,
    })
}

/// Keep panel values inside the GTK / oscmix ranges.
pub fn clamp_reverb_echo(mut live: ReverbEchoLive) -> ReverbEchoLive {
    live.reverb_type = live.reverb_type.clamp(0, 14);
    live.predelay = live.predelay.clamp(0, 999);
    live.lowcut = live.lowcut.clamp(20, 500);
    live.roomscale = snap_f32(live.roomscale, 0.50, 3.00, 0.01);
    live.attack = live.attack.clamp(5, 400);
    live.hold = live.hold.clamp(5, 400);
    live.release = live.release.clamp(5, 400);
    live.highcut = snap_i16(live.highcut, 2000, 20000, 100);
    live.time = snap_f32(live.time, 0.1, 4.9, 0.1);
    live.highdamp = snap_i16(live.highdamp, 2000, 20000, 100);
    live.smooth = live.smooth.clamp(0, 100);
    live.volume_db = snap_f32(live.volume_db, -65.0, 6.0, 0.1);
    live.width = snap_f32(live.width, 0.0, 1.0, 0.01);
    live.echo_type = live.echo_type.clamp(0, 2);
    live.delay = snap_f32(live.delay, 0.0, 2.0, 0.001);
    live.feedback = live.feedback.clamp(0, 100);
    live.echo_highcut = live.echo_highcut.clamp(0, 5);
    live.echo_volume_db = snap_f32(live.echo_volume_db, -65.0, 6.0, 0.1);
    live.echo_width = snap_f32(live.echo_width, 0.0, 1.0, 0.01);
    live
}

fn snap_f32(value: f32, min: f32, max: f32, step: f32) -> f32 {
    let stepped = if step > 0.0 {
        (value / step).round() * step
    } else {
        value
    };
    stepped.clamp(min, max)
}

fn snap_i16(value: i16, min: i16, max: i16, step: i16) -> i16 {
    let clamped = value.clamp(min, max);
    if step <= 1 {
        clamped
    } else {
        let offset = clamped - min;
        min + ((offset + step / 2) / step) * step
    }
}

pub fn writes_for_reverb_echo(before: &ReverbEchoLive, after: &ReverbEchoLive) -> Vec<WriteOp> {
    let mut writes = Vec::new();
    push_global_bool(&mut writes, Control::Reverb, before.reverb, after.reverb);
    push_global_enum(
        &mut writes,
        Control::ReverbType,
        before.reverb_type,
        after.reverb_type,
    );
    push_global_int(
        &mut writes,
        Control::ReverbPredelay,
        before.predelay,
        after.predelay,
    );
    push_global_int(
        &mut writes,
        Control::ReverbLowcut,
        before.lowcut,
        after.lowcut,
    );
    push_global_f32(
        &mut writes,
        Control::ReverbRoomscale,
        before.roomscale,
        after.roomscale,
    );
    push_global_int(
        &mut writes,
        Control::ReverbAttack,
        before.attack,
        after.attack,
    );
    push_global_int(&mut writes, Control::ReverbHold, before.hold, after.hold);
    push_global_int(
        &mut writes,
        Control::ReverbRelease,
        before.release,
        after.release,
    );
    push_global_int(
        &mut writes,
        Control::ReverbHighcut,
        before.highcut,
        after.highcut,
    );
    push_global_f32(&mut writes, Control::ReverbTime, before.time, after.time);
    push_global_int(
        &mut writes,
        Control::ReverbHighdamp,
        before.highdamp,
        after.highdamp,
    );
    push_global_int(
        &mut writes,
        Control::ReverbSmooth,
        before.smooth,
        after.smooth,
    );
    push_global_f32(
        &mut writes,
        Control::ReverbVolume,
        before.volume_db,
        after.volume_db,
    );
    push_global_f32(&mut writes, Control::ReverbWidth, before.width, after.width);
    push_global_bool(&mut writes, Control::Echo, before.echo, after.echo);
    push_global_enum(
        &mut writes,
        Control::EchoType,
        before.echo_type,
        after.echo_type,
    );
    push_global_f32(&mut writes, Control::EchoDelay, before.delay, after.delay);
    push_global_int(
        &mut writes,
        Control::EchoFeedback,
        before.feedback,
        after.feedback,
    );
    push_global_enum(
        &mut writes,
        Control::EchoHighcut,
        before.echo_highcut,
        after.echo_highcut,
    );
    push_global_f32(
        &mut writes,
        Control::EchoVolume,
        before.echo_volume_db,
        after.echo_volume_db,
    );
    push_global_f32(
        &mut writes,
        Control::EchoWidth,
        before.echo_width,
        after.echo_width,
    );
    writes
}

/// Control room values shown in the right-hand panel.
#[derive(Clone, Debug, PartialEq)]
pub struct ControlRoomLive {
    pub main_out: i16,
    pub main_mono: bool,
    pub mute_enable: bool,
    pub dim_reduction_db: f32,
    pub dim: bool,
    pub recall_volume_db: f32,
}

impl Default for ControlRoomLive {
    fn default() -> Self {
        Self {
            main_out: 0,
            main_mono: false,
            mute_enable: false,
            dim_reduction_db: 0.0,
            dim: false,
            recall_volume_db: 0.0,
        }
    }
}

impl ControlRoomLive {
    pub fn same_controls(&self, other: &Self) -> bool {
        self == other
    }
}

/// Stereo output pairs 1/2 … 19/20, then None. Names come from the device.
pub fn main_out_labels(snap: Option<&UcxiiState>) -> Vec<String> {
    let mut labels = Vec::with_capacity(11);
    for pair in 0..10 {
        let (left, right) = pair_names(RowKind::Output, pair, snap);
        labels.push(crate::pair::stereo_pair_name(&left, &right));
    }
    labels.push("None".into());
    labels
}

/// Dropdown slot for a card main-out value. `-1` is None.
pub fn main_out_index(value: i16) -> usize {
    if value == -1 {
        10
    } else {
        value.clamp(0, 9) as usize
    }
}

/// Card main-out value for a dropdown slot. Slot 10 is None (`-1`).
pub fn main_out_value(index: usize) -> i16 {
    if index >= 10 {
        -1
    } else {
        index as i16
    }
}

pub fn control_room_from_snapshot(snap: &UcxiiState) -> ControlRoomLive {
    clamp_control_room(ControlRoomLive {
        main_out: snap.globals.control_room_main_out,
        main_mono: snap.globals.control_room_main_mono,
        mute_enable: snap.globals.control_room_mute_enable,
        dim_reduction_db: snap.globals.control_room_dim_reduction_db,
        dim: snap.globals.control_room_dim,
        recall_volume_db: snap.globals.control_room_recall_volume_db,
    })
}

/// Keep dim reduction and recall inside the GTK / oscmix ranges.
pub fn clamp_control_room(mut live: ControlRoomLive) -> ControlRoomLive {
    if live.main_out != -1 {
        live.main_out = live.main_out.clamp(0, 9);
    }
    live.dim_reduction_db = snap_f32(live.dim_reduction_db, -65.0, 0.0, 0.1);
    live.recall_volume_db = snap_f32(live.recall_volume_db, -65.0, 0.0, 0.1);
    live
}

pub fn writes_for_control_room(before: &ControlRoomLive, after: &ControlRoomLive) -> Vec<WriteOp> {
    let mut writes = Vec::new();
    push_global_enum(
        &mut writes,
        Control::CtlroomMainOut,
        before.main_out,
        after.main_out,
    );
    push_global_bool(
        &mut writes,
        Control::CtlroomMainMono,
        before.main_mono,
        after.main_mono,
    );
    push_global_bool(
        &mut writes,
        Control::CtlroomMuteEnable,
        before.mute_enable,
        after.mute_enable,
    );
    push_global_f32(
        &mut writes,
        Control::CtlroomDimReduction,
        before.dim_reduction_db,
        after.dim_reduction_db,
    );
    push_global_bool(&mut writes, Control::CtlroomDim, before.dim, after.dim);
    push_global_f32(
        &mut writes,
        Control::CtlroomRecallVolume,
        before.recall_volume_db,
        after.recall_volume_db,
    );
    writes
}

/// One Room EQ band. Bands 2–7 have no type register.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RoomEqBandLive {
    pub kind: i16,
    pub gain_db: f32,
    pub freq: i16,
    pub q: f32,
}

impl Default for RoomEqBandLive {
    fn default() -> Self {
        Self {
            kind: 0,
            gain_db: 0.0,
            freq: 1000,
            q: 0.7,
        }
    }
}

/// Room EQ for one hardware output.
#[derive(Clone, Debug, PartialEq)]
pub struct RoomEqChannelLive {
    pub enabled: bool,
    pub delay_s: f32,
    pub bands: [RoomEqBandLive; 9],
}

impl Default for RoomEqChannelLive {
    fn default() -> Self {
        Self {
            enabled: false,
            delay_s: 0.0,
            bands: [RoomEqBandLive::default(); 9],
        }
    }
}

/// Room EQ values for all 20 hardware outputs.
#[derive(Clone, Debug, PartialEq)]
pub struct RoomEqLive {
    pub outputs: [RoomEqChannelLive; OUTPUTS],
}

impl Default for RoomEqLive {
    fn default() -> Self {
        Self {
            outputs: std::array::from_fn(|_| RoomEqChannelLive::default()),
        }
    }
}

impl RoomEqLive {
    pub fn same_controls(&self, other: &Self) -> bool {
        self == other
    }
}

pub const ROOMEQ_BAND1_TYPES: &[&str] = &["Peak", "Low Shelf", "High Pass", "Low Pass"];
pub const ROOMEQ_BAND89_TYPES: &[&str] = &["Peak", "High Shelf", "Low Pass", "High Pass"];

pub fn room_eq_band_has_type(band: usize) -> bool {
    band == 0 || band == 7 || band == 8
}

/// User's Guide 25.3.3: Delay 0 ms to 42 ms, steps of 0.01 ms.
/// Protocol wiki `35d0`: `int*100, 0.00ms-42.5ms`, so one raw count is 0.01 ms.
pub const ROOMEQ_DELAY_MAX_MS: f32 = 42.0;
pub const ROOMEQ_DELAY_STEP_MS: f32 = 0.01;

pub fn room_eq_delay_ms(delay_s: f32) -> f32 {
    delay_s
}

pub fn room_eq_delay_s_from_ms(delay_ms: f32) -> f32 {
    delay_ms
}

/// Older `ui.toml` stored the oscmix/crate float `raw * 0.001`.
fn room_eq_saved_delay_ms(channel: &SavedRoomEqChannel) -> f32 {
    if let Some(delay_ms) = channel.delay_ms {
        delay_ms
    } else {
        channel.delay_s * 10.0
    }
}

pub fn room_eq_from_snapshot(snap: &UcxiiState) -> RoomEqLive {
    room_eq_restore(snap, None).0
}

/// Dump fields win. A missing dump field keeps the saved value, or the default.
pub fn room_eq_restore(snap: &UcxiiState, saved: Option<&SavedRoomEq>) -> (RoomEqLive, bool) {
    let saved = saved.and_then(room_eq_from_saved);
    let mut live = RoomEqLive::default();
    let mut missing = false;
    for out in 0..OUTPUTS {
        let fallback = saved
            .as_ref()
            .map(|saved| saved.outputs[out].clone())
            .unwrap_or_default();
        let (channel, channel_missing) = room_eq_channel_restore(snap, out as u8, &fallback);
        live.outputs[out] = channel;
        missing |= channel_missing;
    }
    (live, missing)
}

pub fn saved_from_room_eq(live: &RoomEqLive) -> SavedRoomEq {
    SavedRoomEq {
        outputs: live
            .outputs
            .iter()
            .map(|channel| SavedRoomEqChannel {
                enabled: channel.enabled,
                delay_s: room_eq_delay_ms(channel.delay_s),
                delay_ms: Some(room_eq_delay_ms(channel.delay_s)),
                bands: channel
                    .bands
                    .iter()
                    .map(|band| SavedRoomEqBand {
                        kind: band.kind,
                        gain_db: band.gain_db,
                        freq: band.freq,
                        q: band.q,
                    })
                    .collect(),
            })
            .collect(),
    }
}

fn room_eq_from_saved(saved: &SavedRoomEq) -> Option<RoomEqLive> {
    if saved.outputs.len() != OUTPUTS {
        return None;
    }
    let mut live = RoomEqLive::default();
    for (out, channel) in saved.outputs.iter().enumerate() {
        if channel.bands.len() != 9 {
            return None;
        }
        live.outputs[out] = clamp_room_eq_channel(RoomEqChannelLive {
            enabled: channel.enabled,
            delay_s: room_eq_saved_delay_ms(channel),
            bands: std::array::from_fn(|band| RoomEqBandLive {
                kind: channel.bands[band].kind,
                gain_db: channel.bands[band].gain_db,
                freq: channel.bands[band].freq,
                q: channel.bands[band].q,
            }),
        });
    }
    Some(live)
}

fn room_eq_channel_restore(
    snap: &UcxiiState,
    out: u8,
    fallback: &RoomEqChannelLive,
) -> (RoomEqChannelLive, bool) {
    let mut missing = false;
    let enabled = match room_eq_field(snap, out, Control::RoomEq, &mut missing) {
        Some(0) => false,
        Some(1) => true,
        Some(_) => {
            // This card dumps 50 on the enable register. That is not on or off.
            missing = true;
            fallback.enabled
        }
        None => fallback.enabled,
    };
    let delay_s = room_eq_field(snap, out, Control::RoomEqDelay, &mut missing)
        .map(|raw| room_eq_scaled_raw(Control::RoomEqDelay, raw))
        .unwrap_or(fallback.delay_s);
    let bands = std::array::from_fn(|band| RoomEqBandLive {
        kind: if room_eq_band_has_type(band) {
            room_eq_field(snap, out, room_eq_band_type_ctl(band), &mut missing)
                .unwrap_or(fallback.bands[band].kind)
        } else {
            0
        },
        gain_db: room_eq_field(snap, out, room_eq_band_gain_ctl(band), &mut missing)
            .map(|raw| room_eq_scaled_raw(room_eq_band_gain_ctl(band), raw))
            .unwrap_or(fallback.bands[band].gain_db),
        freq: room_eq_field(snap, out, room_eq_band_freq_ctl(band), &mut missing)
            .unwrap_or(fallback.bands[band].freq),
        q: room_eq_field(snap, out, room_eq_band_q_ctl(band), &mut missing)
            .map(|raw| room_eq_scaled_raw(room_eq_band_q_ctl(band), raw))
            .unwrap_or(fallback.bands[band].q),
    });
    (
        clamp_room_eq_channel(RoomEqChannelLive {
            enabled,
            delay_s,
            bands,
        }),
        missing,
    )
}

fn room_eq_field(snap: &UcxiiState, out: u8, ctl: Control, missing: &mut bool) -> Option<i16> {
    let Ok(write) = rme_ucxii::ctl_to_reg(ctl, Target::Output(out)) else {
        *missing = true;
        return None;
    };
    let read = rme_ucxii::roomeq_read_reg(write).unwrap_or(write);
    let value = snap
        .registers
        .get(&read)
        .copied()
        .or_else(|| snap.registers.get(&write).copied());
    if value.is_none() {
        *missing = true;
    }
    value
}

fn room_eq_scaled_raw(ctl: Control, raw: i16) -> f32 {
    if let Some(scale) = rme_ucxii::scale_for(ctl) {
        rme_ucxii::from_fixed(raw, scale)
    } else {
        raw as f32
    }
}

pub fn clamp_room_eq_channel(mut live: RoomEqChannelLive) -> RoomEqChannelLive {
    live.delay_s = snap_f32(live.delay_s, 0.0, ROOMEQ_DELAY_MAX_MS, ROOMEQ_DELAY_STEP_MS);
    for (index, band) in live.bands.iter_mut().enumerate() {
        if room_eq_band_has_type(index) {
            band.kind = band.kind.clamp(0, 3);
        } else {
            band.kind = 0;
        }
        band.gain_db = snap_f32(band.gain_db, -20.0, 20.0, 0.1);
        band.freq = band.freq.clamp(20, 20000);
        band.q = snap_f32(band.q, 0.4, 9.9, 0.1);
    }
    live
}

/// Write saved enable when the dump enable register is not 0 or 1.
pub fn writes_for_invalid_room_eq_enable(snap: &UcxiiState, live: &RoomEqLive) -> Vec<WriteOp> {
    let mut writes = Vec::new();
    for out in 0..OUTPUTS {
        let mut missing = false;
        match room_eq_field(snap, out as u8, Control::RoomEq, &mut missing) {
            Some(0) | Some(1) => {}
            _ => writes.push(WriteOp::Set {
                ctl: Control::RoomEq,
                target: Target::Output(out as u8),
                value: Value::Bool(live.outputs[out].enabled),
            }),
        }
    }
    writes
}

pub fn writes_for_room_eq(before: &RoomEqLive, after: &RoomEqLive) -> Vec<WriteOp> {
    let mut writes = Vec::new();
    for out in 0..OUTPUTS {
        let a = &before.outputs[out];
        let b = &after.outputs[out];
        let target = Target::Output(out as u8);
        if a.enabled != b.enabled {
            writes.push(WriteOp::Set {
                ctl: Control::RoomEq,
                target,
                value: Value::Bool(b.enabled),
            });
        }
        if (a.delay_s - b.delay_s).abs() > 1e-3 {
            writes.push(WriteOp::Set {
                ctl: Control::RoomEqDelay,
                target,
                value: Value::Float(b.delay_s),
            });
        }
        for band in 0..9 {
            writes_for_room_eq_band(&mut writes, target, band, &a.bands[band], &b.bands[band]);
        }
    }
    writes
}

fn writes_for_room_eq_band(
    writes: &mut Vec<WriteOp>,
    target: Target,
    band: usize,
    before: &RoomEqBandLive,
    after: &RoomEqBandLive,
) {
    if room_eq_band_has_type(band) && before.kind != after.kind {
        writes.push(WriteOp::Set {
            ctl: room_eq_band_type_ctl(band),
            target,
            value: Value::Enum(after.kind as i32),
        });
    }
    if (before.gain_db - after.gain_db).abs() > 1e-4 {
        writes.push(WriteOp::Set {
            ctl: room_eq_band_gain_ctl(band),
            target,
            value: Value::Float(after.gain_db),
        });
    }
    if before.freq != after.freq {
        writes.push(WriteOp::Set {
            ctl: room_eq_band_freq_ctl(band),
            target,
            value: Value::Int(after.freq as i32),
        });
    }
    if (before.q - after.q).abs() > 1e-4 {
        writes.push(WriteOp::Set {
            ctl: room_eq_band_q_ctl(band),
            target,
            value: Value::Float(after.q),
        });
    }
}

fn room_eq_band_type_ctl(band: usize) -> Control {
    match band {
        0 => Control::RoomEqBand1Type,
        7 => Control::RoomEqBand8Type,
        _ => Control::RoomEqBand9Type,
    }
}

fn room_eq_band_gain_ctl(band: usize) -> Control {
    match band {
        0 => Control::RoomEqBand1Gain,
        1 => Control::RoomEqBand2Gain,
        2 => Control::RoomEqBand3Gain,
        3 => Control::RoomEqBand4Gain,
        4 => Control::RoomEqBand5Gain,
        5 => Control::RoomEqBand6Gain,
        6 => Control::RoomEqBand7Gain,
        7 => Control::RoomEqBand8Gain,
        _ => Control::RoomEqBand9Gain,
    }
}

fn room_eq_band_freq_ctl(band: usize) -> Control {
    match band {
        0 => Control::RoomEqBand1Freq,
        1 => Control::RoomEqBand2Freq,
        2 => Control::RoomEqBand3Freq,
        3 => Control::RoomEqBand4Freq,
        4 => Control::RoomEqBand5Freq,
        5 => Control::RoomEqBand6Freq,
        6 => Control::RoomEqBand7Freq,
        7 => Control::RoomEqBand8Freq,
        _ => Control::RoomEqBand9Freq,
    }
}

fn room_eq_band_q_ctl(band: usize) -> Control {
    match band {
        0 => Control::RoomEqBand1Q,
        1 => Control::RoomEqBand2Q,
        2 => Control::RoomEqBand3Q,
        3 => Control::RoomEqBand4Q,
        4 => Control::RoomEqBand5Q,
        5 => Control::RoomEqBand6Q,
        6 => Control::RoomEqBand7Q,
        7 => Control::RoomEqBand8Q,
        _ => Control::RoomEqBand9Q,
    }
}

fn is_room_eq(ctl: Control) -> bool {
    matches!(
        ctl,
        Control::RoomEq
            | Control::RoomEqDelay
            | Control::RoomEqBand1Type
            | Control::RoomEqBand1Gain
            | Control::RoomEqBand1Freq
            | Control::RoomEqBand1Q
            | Control::RoomEqBand2Gain
            | Control::RoomEqBand2Freq
            | Control::RoomEqBand2Q
            | Control::RoomEqBand3Gain
            | Control::RoomEqBand3Freq
            | Control::RoomEqBand3Q
            | Control::RoomEqBand4Gain
            | Control::RoomEqBand4Freq
            | Control::RoomEqBand4Q
            | Control::RoomEqBand5Gain
            | Control::RoomEqBand5Freq
            | Control::RoomEqBand5Q
            | Control::RoomEqBand6Gain
            | Control::RoomEqBand6Freq
            | Control::RoomEqBand6Q
            | Control::RoomEqBand7Gain
            | Control::RoomEqBand7Freq
            | Control::RoomEqBand7Q
            | Control::RoomEqBand8Type
            | Control::RoomEqBand8Gain
            | Control::RoomEqBand8Freq
            | Control::RoomEqBand8Q
            | Control::RoomEqBand9Type
            | Control::RoomEqBand9Gain
            | Control::RoomEqBand9Freq
            | Control::RoomEqBand9Q
    )
}

fn push_global_bool(writes: &mut Vec<WriteOp>, ctl: Control, before: bool, after: bool) {
    if before != after {
        writes.push(WriteOp::Set {
            ctl,
            target: Target::Global,
            value: Value::Bool(after),
        });
    }
}

fn push_global_enum(writes: &mut Vec<WriteOp>, ctl: Control, before: i16, after: i16) {
    if before != after {
        writes.push(WriteOp::Set {
            ctl,
            target: Target::Global,
            value: Value::Enum(after as i32),
        });
    }
}

fn push_global_int(writes: &mut Vec<WriteOp>, ctl: Control, before: i16, after: i16) {
    if before != after {
        writes.push(WriteOp::Set {
            ctl,
            target: Target::Global,
            value: Value::Int(after as i32),
        });
    }
}

fn push_global_f32(writes: &mut Vec<WriteOp>, ctl: Control, before: f32, after: f32) {
    if (before - after).abs() > 1e-4 {
        writes.push(WriteOp::Set {
            ctl,
            target: Target::Global,
            value: Value::Float(after),
        });
    }
}

pub fn submix_labels() -> Vec<&'static str> {
    vec![
        "Analog 1/2",
        "Analog 3/4",
        "Analog 5/6",
        "Phones 7/8",
        "SPDIF",
        "AES",
        "ADAT 1/2",
        "ADAT 3/4",
        "ADAT 5/6",
        "ADAT 7/8",
    ]
}

pub fn submix_output_index(pair_or_bus: usize) -> u8 {
    (pair_or_bus * 2).min(OUTPUTS - 2) as u8
}

/// Dropdown slot for a stored hardware output index (even left channel of the pair).
pub fn submix_slot_for_output(output: u8) -> usize {
    let labels = submix_labels();
    (output as usize / 2).min(labels.len().saturating_sub(1))
}

#[cfg(test)]
mod tests {
    use super::{
        apply_mix_writes_locally, apply_saved_routing, apply_write, apply_writes_locally,
        capture_routing, clamp_room_eq_channel, clock_hardware_from_snapshot, coalesce_writes,
        control_room_from_snapshot, keep_saved_playback_mix, live_from_config, live_from_snapshot,
        main_out_index, main_out_labels, main_out_value, record_mix_writes,
        reverb_echo_from_snapshot, room_eq_delay_ms, room_eq_delay_s_from_ms,
        room_eq_from_snapshot, room_eq_restore, saved_from_room_eq, submix_labels,
        submix_output_index, submix_slot_for_output, writes_for_clock_hardware,
        writes_for_control_room, writes_for_edit, writes_for_reverb_echo, writes_for_room_eq,
        ClockHardwareLive, ControlRoomLive, ReverbEchoLive, RoomEqChannelLive, RoomEqLive, RowKind,
        WriteOp,
    };
    use crate::config::{MixerConfig, SavedRouting, SavedSend};
    use rme_ucxii::map::mix_level_reg;
    use rme_ucxii::map::playback_fx_reg;
    use rme_ucxii::{
        open_fake, output_info, Control, FakeHandle, MixSource, SessionOptions, Target, UcxiiState,
        Value,
    };
    use std::time::Duration;

    #[test]
    fn submix_labels_match_hardware_pairs() {
        let labels = submix_labels();
        assert_eq!(
            labels,
            [
                "Analog 1/2",
                "Analog 3/4",
                "Analog 5/6",
                "Phones 7/8",
                "SPDIF",
                "AES",
                "ADAT 1/2",
                "ADAT 3/4",
                "ADAT 5/6",
                "ADAT 7/8",
            ]
        );
        assert_eq!(submix_output_index(3), 6);
        assert_eq!(submix_output_index(4), 8);
        assert_eq!(submix_output_index(5), 10);
        assert_eq!(submix_output_index(6), 12);
        assert_eq!(submix_output_index(9), 18);
        assert_eq!(output_info(6).unwrap().name, "Phones 7");
        assert_eq!(output_info(8).unwrap().name, "SPDIF L");
        assert_eq!(output_info(10).unwrap().name, "AES L");
        assert_eq!(output_info(12).unwrap().name, "ADAT 1");
        assert_eq!(output_info(18).unwrap().name, "ADAT 7");
        assert_eq!(labels[submix_slot_for_output(6)], "Phones 7/8");
        assert_eq!(labels[submix_slot_for_output(8)], "SPDIF");
        assert_eq!(labels[submix_slot_for_output(10)], "AES");
        assert_eq!(labels[submix_slot_for_output(12)], "ADAT 1/2");
        assert_eq!(labels[submix_slot_for_output(16)], "ADAT 5/6");
        assert_eq!(labels[submix_slot_for_output(18)], "ADAT 7/8");
    }

    #[test]
    fn input_live_uses_mix_send_and_mute() {
        let mut snap = UcxiiState::new();
        snap.inputs[0].mute = true;
        snap.inputs[0].stereo = true;
        snap.inputs[0].name = "Mic/Line 1".into();
        let live = live_from_snapshot(RowKind::Input, 0, &snap, &MixerConfig::default());
        assert!(live.mute_l);
        assert!(live.stereo);
    }

    fn stereo_input_send(snap: &mut UcxiiState, width: i16) {
        snap.inputs[0].stereo = true;
        snap.inputs[1].stereo = true;
        snap.sources.stereo[0] = true;
        snap.sources.stereo[1] = true;
        snap.mix.output_stereo[0] = true;
        snap.mix.output_stereo[1] = true;
        snap.outputs[0].stereo = true;
        snap.outputs[1].stereo = true;
        rme_ucxii::mix::set_level(
            &mut snap.mix,
            &snap.sources,
            0,
            0,
            true,
            &rme_ucxii::mix::Level {
                vol: 1.0,
                pan: 0,
                width,
            },
        );
        snap.sources.width[0] = width;
        snap.sources.width[1] = width;
        snap.rebuild_ui();
    }

    #[test]
    fn input_width_edit_writes_mix_send() {
        let mut snap = UcxiiState::new();
        stereo_input_send(&mut snap, 100);
        let mut config = MixerConfig::default();
        let before = live_from_snapshot(RowKind::Input, 0, &snap, &config);
        assert_eq!(before.settings_stereo.width, 100);
        let mut after = before.clone();
        after.settings_stereo.width = 40;
        let writes = writes_for_edit(RowKind::Input, 0, &before, &after, Some(&snap), &mut config);
        assert_eq!(
            writes,
            vec![WriteOp::Mix {
                output: 0,
                source: MixSource::Input(0),
                send: rme_ucxii::MixSend {
                    db: after.left_db,
                    pan: after.balance,
                    width: 40,
                },
            }]
        );

        apply_mix_writes_locally(&mut snap, &writes);
        let live = live_from_snapshot(RowKind::Input, 0, &snap, &config);
        assert_eq!(live.settings_stereo.width, 40);
        let mut routing = SavedRouting::default();
        record_mix_writes(&mut routing, Some(&snap), &writes);
        let input = routing.input_sends().expect("input table");
        assert_eq!(input[0][0].width, 40);

        let fake = FakeHandle::new();
        fake.set_echo_writes(false);
        let session = open_fake(fake.clone(), fast_opts()).expect("open fake");
        session.set_stereo(false, 0, true).expect("pair inputs");
        session.set_stereo(true, 0, true).expect("pair outputs");
        session
            .set_mix(
                0,
                MixSource::Input(0),
                rme_ucxii::MixSend {
                    db: 0.0,
                    pan: 0,
                    width: 100,
                },
            )
            .unwrap();
        for write in &writes {
            apply_write(&session, write).unwrap();
        }
        let send = session.snapshot().mix_send(0, MixSource::Input(0));
        assert_eq!(send.width, 40);
        session.close().unwrap();
    }

    #[test]
    fn playback_width_edit_writes_mix_send() {
        let mut snap = UcxiiState::new();
        snap.mix.output_stereo[6] = true;
        snap.mix.output_stereo[7] = true;
        snap.outputs[6].stereo = true;
        snap.outputs[7].stereo = true;
        snap.sources.stereo[20] = true;
        snap.sources.stereo[21] = true;
        snap.playbacks[0].stereo = true;
        rme_ucxii::mix::set_level(
            &mut snap.mix,
            &snap.sources,
            6,
            20,
            true,
            &rme_ucxii::mix::Level {
                vol: 1.0,
                pan: -10,
                width: 100,
            },
        );
        snap.rebuild_ui();
        let mut config = MixerConfig::default();
        config.submix = 6;
        config.playback_stereo[0] = true;
        let before = live_from_snapshot(RowKind::Playback, 0, &snap, &config);
        let mut after = before.clone();
        after.settings_stereo.width = -20;
        let writes = writes_for_edit(
            RowKind::Playback,
            0,
            &before,
            &after,
            Some(&snap),
            &mut config,
        );
        assert_eq!(writes.len(), 1);
        match &writes[0] {
            WriteOp::Mix {
                output,
                source,
                send,
            } => {
                assert_eq!(*output, 6);
                assert_eq!(*source, MixSource::Playback(0));
                assert_eq!(send.width, -20);
                assert_eq!(send.pan, after.balance);
                assert!((send.db - after.left_db).abs() < 0.05);
            }
            other => panic!("expected mix write, got {other:?}"),
        }
    }

    #[test]
    fn width_edit_skipped_when_source_or_submix_is_mono() {
        let mut snap = UcxiiState::new();
        stereo_input_send(&mut snap, 100);
        let mut config = MixerConfig::default();
        let before = live_from_snapshot(RowKind::Input, 0, &snap, &config);
        let mut after = before.clone();
        after.stereo = false;
        after.settings_stereo.width = 10;
        let writes = writes_for_edit(RowKind::Input, 0, &before, &after, Some(&snap), &mut config);
        assert!(!writes
            .iter()
            .any(|write| matches!(write, WriteOp::Mix { send, .. } if send.width == 10)));

        snap.mix.output_stereo[0] = false;
        snap.mix.output_stereo[1] = false;
        snap.outputs[0].stereo = false;
        snap.outputs[1].stereo = false;
        let before = live_from_snapshot(RowKind::Input, 0, &snap, &config);
        let mut after = before.clone();
        after.stereo = true;
        after.settings_stereo.width = 10;
        let writes = writes_for_edit(RowKind::Input, 0, &before, &after, Some(&snap), &mut config);
        assert!(writes.is_empty());
    }

    #[test]
    fn output_crossfeed_above_five_reads_as_five_without_a_write() {
        let mut snap = UcxiiState::new();
        snap.outputs[0].stereo = true;
        snap.outputs[1].stereo = true;
        snap.outputs[0].crossfeed = 10;
        let mut config = MixerConfig::default();
        let live = live_from_snapshot(RowKind::Output, 0, &snap, &config);
        assert_eq!(live.settings_stereo.crossfeed, 5);
        assert_eq!(live.settings_l.crossfeed, 5);
        let writes = writes_for_edit(RowKind::Output, 0, &live, &live, Some(&snap), &mut config);
        assert!(writes.is_empty());
        assert_eq!(snap.outputs[0].crossfeed, 10);
    }

    #[test]
    fn output_crossfeed_edit_writes_the_left_channel() {
        let mut snap = UcxiiState::new();
        snap.outputs[0].stereo = true;
        snap.outputs[1].stereo = true;
        snap.outputs[0].crossfeed = 10;
        let mut config = MixerConfig::default();
        let before = live_from_snapshot(RowKind::Output, 0, &snap, &config);
        let mut after = before.clone();
        after.settings_stereo.crossfeed = 4;
        let writes = writes_for_edit(
            RowKind::Output,
            0,
            &before,
            &after,
            Some(&snap),
            &mut config,
        );
        assert_eq!(
            writes,
            vec![WriteOp::Set {
                ctl: Control::OutputCrossfeed,
                target: Target::Output(0),
                value: Value::Int(4),
            }]
        );
    }

    #[test]
    fn output_settings_width_is_not_written() {
        let mut snap = UcxiiState::new();
        snap.outputs[0].stereo = true;
        snap.outputs[1].stereo = true;
        let mut config = MixerConfig::default();
        let before = live_from_snapshot(RowKind::Output, 0, &snap, &config);
        let mut after = before.clone();
        after.settings_stereo.width = 25;
        let writes = writes_for_edit(
            RowKind::Output,
            0,
            &before,
            &after,
            Some(&snap),
            &mut config,
        );
        assert!(writes.is_empty());
    }

    #[test]
    fn output_volume_edit_writes_both_stereo_sides() {
        let mut snap = UcxiiState::new();
        snap.outputs[0].stereo = true;
        snap.outputs[1].stereo = true;
        let mut config = MixerConfig::default();
        let before = live_from_snapshot(RowKind::Output, 0, &snap, &config);
        let mut after = before.clone();
        after.stereo = true;
        after.left_db = -6.0;
        let writes = writes_for_edit(
            RowKind::Output,
            0,
            &before,
            &after,
            Some(&snap),
            &mut config,
        );
        assert!(writes.len() >= 2);
    }

    #[test]
    fn stereo_output_pan_writes_both_sides() {
        let mut snap = UcxiiState::new();
        snap.outputs[0].stereo = true;
        snap.outputs[1].stereo = true;
        let mut config = MixerConfig::default();
        let before = live_from_snapshot(RowKind::Output, 0, &snap, &config);
        let mut after = before.clone();
        after.stereo = true;
        after.pan_l = -40;
        let writes = writes_for_edit(
            RowKind::Output,
            0,
            &before,
            &after,
            Some(&snap),
            &mut config,
        );
        assert_eq!(
            writes,
            vec![
                WriteOp::Set {
                    ctl: Control::OutputPan,
                    target: Target::Output(0),
                    value: Value::Int(-40),
                },
                WriteOp::Set {
                    ctl: Control::OutputPan,
                    target: Target::Output(1),
                    value: Value::Int(-40),
                },
            ]
        );

        let fake = FakeHandle::new();
        fake.set_echo_writes(false);
        let session = open_fake(fake.clone(), fast_opts()).expect("open fake");
        for write in &writes {
            apply_write(&session, write).unwrap();
        }
        let snap = session.snapshot();
        assert_eq!(snap.outputs[0].pan, -40);
        assert_eq!(snap.outputs[1].pan, -40);
        session.close().unwrap();
    }

    #[test]
    fn mono_output_pan_writes_each_visible_side() {
        let mut snap = UcxiiState::new();
        snap.outputs[0].stereo = false;
        snap.outputs[1].stereo = false;
        let mut config = MixerConfig::default();
        let before = live_from_snapshot(RowKind::Output, 0, &snap, &config);
        let mut after = before.clone();
        after.stereo = false;
        after.pan_l = 25;
        after.pan_r = -15;
        let writes = writes_for_edit(
            RowKind::Output,
            0,
            &before,
            &after,
            Some(&snap),
            &mut config,
        );
        assert_eq!(
            writes,
            vec![
                WriteOp::Set {
                    ctl: Control::OutputPan,
                    target: Target::Output(0),
                    value: Value::Int(25),
                },
                WriteOp::Set {
                    ctl: Control::OutputPan,
                    target: Target::Output(1),
                    value: Value::Int(-15),
                },
            ]
        );
    }

    #[test]
    fn coalesce_keeps_latest_output_volume() {
        let mut pending = Vec::new();
        coalesce_writes(
            &mut pending,
            vec![WriteOp::Set {
                ctl: Control::OutputVolume,
                target: Target::Output(6),
                value: Value::Float(-12.0),
            }],
        );
        coalesce_writes(
            &mut pending,
            vec![WriteOp::Set {
                ctl: Control::OutputVolume,
                target: Target::Output(6),
                value: Value::Float(-18.0),
            }],
        );
        assert_eq!(pending.len(), 1);
        assert_eq!(
            pending[0],
            WriteOp::Set {
                ctl: Control::OutputVolume,
                target: Target::Output(6),
                value: Value::Float(-18.0),
            }
        );
    }

    fn silent_table() -> Vec<Vec<SavedSend>> {
        vec![vec![SavedSend::default(); 20]; 20]
    }

    fn fast_opts() -> SessionOptions {
        SessionOptions {
            heartbeat_interval: Duration::from_millis(40),
            meter_interval: Duration::from_millis(30),
            refresh_timeout: Duration::from_millis(500),
            dump_settle: Duration::from_millis(30),
            reconnect: false,
            restore: Default::default(),
        }
    }

    #[test]
    fn input_dynamics_toggle_writes_through_session_set() {
        let snap = UcxiiState::new();
        let mut config = MixerConfig::default();
        let before = live_from_snapshot(RowKind::Input, 0, &snap, &config);
        let mut after = before.clone();
        after.dynamics_stereo.dynamics = true;
        after.dynamics_l.dynamics = true;
        after.dynamics_r.dynamics = true;
        let writes = writes_for_edit(RowKind::Input, 0, &before, &after, Some(&snap), &mut config);
        assert!(writes.iter().any(|write| matches!(
            write,
            WriteOp::Set {
                ctl: Control::Dynamics,
                target: Target::Input(0),
                value: Value::Bool(true),
            }
        )));

        let fake = FakeHandle::new();
        fake.set_echo_writes(false);
        let session = open_fake(fake.clone(), fast_opts()).expect("open fake");
        for write in &writes {
            apply_write(&session, write).unwrap();
        }
        assert!(session.snapshot().inputs[0].fx.dynamics);
        session.close().unwrap();
    }

    #[test]
    fn capture_keeps_playback_sends_the_card_does_not_report() {
        let mut snap = UcxiiState::new();
        snap.mix.output_stereo[6] = true;
        snap.mix.output_stereo[7] = true;
        snap.sources.stereo[20] = true;
        snap.sources.stereo[21] = true;
        rme_ucxii::mix::set_level(
            &mut snap.mix,
            &snap.sources,
            6,
            20,
            true,
            &rme_ucxii::mix::Level {
                vol: 1.0,
                pan: 0,
                width: 100,
            },
        );
        snap.rebuild_ui();
        let routing = capture_routing(&snap, None, false, true);
        let playback = routing.playback_sends().expect("playback table");
        assert!((playback[6][0].db - 0.0).abs() < 0.05);
        assert!(playback[0][0].db.is_infinite() && playback[0][0].db.is_sign_negative());
        assert!(routing.input.is_none());
    }

    #[test]
    fn saved_playback_routing_is_written_after_open() {
        let fake = FakeHandle::new();
        fake.set_echo_writes(false);
        let session = open_fake(fake.clone(), fast_opts()).expect("open fake");
        let mut playback = silent_table();
        playback[6][0] = SavedSend {
            db: 0.0,
            pan: 0,
            width: 100,
        };
        playback[6][1] = SavedSend {
            db: 0.0,
            pan: 0,
            width: 100,
        };
        playback[7][0] = SavedSend {
            db: 0.0,
            pan: 0,
            width: 100,
        };
        playback[7][1] = SavedSend {
            db: 0.0,
            pan: 0,
            width: 100,
        };
        apply_saved_routing(
            &session,
            &SavedRouting {
                input: None,
                playback: Some(playback),
            },
        )
        .unwrap();
        let snap = session.snapshot();
        let send = snap.mix_send(6, MixSource::Playback(0));
        assert!((send.db - 0.0).abs() < 0.05);
        let analog = snap.mix_send(0, MixSource::Playback(0));
        assert!(analog.db.is_infinite() && analog.db.is_sign_negative());
        let written = fake.written_registers();
        let phones = mix_level_reg(6, 20).unwrap();
        assert!(
            written.iter().any(|(reg, _)| *reg == phones),
            "playback mix level for Phones 7 should be written"
        );
        session.close().unwrap();
    }

    #[test]
    fn record_mix_writes_stores_playback_pair() {
        let mut snap = UcxiiState::new();
        snap.mix.output_stereo[6] = true;
        snap.mix.output_stereo[7] = true;
        snap.sources.stereo[20] = true;
        snap.sources.stereo[21] = true;
        let mut routing = SavedRouting::default();
        record_mix_writes(
            &mut routing,
            Some(&snap),
            &[WriteOp::Mix {
                output: 6,
                source: MixSource::Playback(0),
                send: rme_ucxii::MixSend {
                    db: -3.0,
                    pan: 0,
                    width: 100,
                },
            }],
        );
        let playback = routing.playback_sends().expect("playback table");
        assert_eq!(playback[6][0].db, -3.0);
        assert_eq!(playback[7][1].db, -3.0);
        assert!(playback[0][0].db.is_infinite());
    }

    #[test]
    fn missing_routing_writes_no_mix_levels() {
        let fake = FakeHandle::new();
        fake.set_echo_writes(false);
        let session = open_fake(fake.clone(), fast_opts()).expect("open fake");
        fake.take_outgoing();
        apply_saved_routing(&session, &SavedRouting::default()).unwrap();
        let mix_writes = fake
            .written_registers()
            .into_iter()
            .filter(|(reg, _)| (0x4000..0x4500).contains(reg))
            .count();
        assert_eq!(mix_writes, 0);
        session.close().unwrap();
    }

    #[test]
    fn playback_settings_read_snapshot_not_placeholders() {
        let mut snap = UcxiiState::new();
        snap.playbacks[0].fx_send_db = -12.0;
        snap.playbacks[0].phase = true;
        snap.playbacks[1].phase = true;
        snap.playbacks[0].ms_proc = true;
        snap.sources.phase[20] = true;
        snap.sources.phase[21] = true;
        snap.sources.ms_proc[20] = true;
        let live = live_from_snapshot(RowKind::Playback, 0, &snap, &MixerConfig::default());
        assert!((live.settings_stereo.fx_db + 12.0).abs() < 0.05);
        assert!(live.settings_stereo.phase_l);
        assert!(live.settings_stereo.phase_r);
        assert!(live.settings_stereo.ms_proc);
    }

    #[test]
    fn playback_mute_and_settings_write_the_card() {
        let mut snap = UcxiiState::new();
        snap.sources.stereo[20] = true;
        snap.sources.stereo[21] = true;
        snap.playbacks[0].stereo = true;
        snap.mix.output_stereo[6] = true;
        snap.mix.output_stereo[7] = true;
        rme_ucxii::mix::set_level(
            &mut snap.mix,
            &snap.sources,
            6,
            20,
            true,
            &rme_ucxii::mix::Level {
                vol: 1.0,
                pan: 0,
                width: 100,
            },
        );
        snap.rebuild_ui();
        let mut config = MixerConfig::default();
        config.submix = 6;
        config.playback_stereo[0] = true;
        let before = live_from_snapshot(RowKind::Playback, 0, &snap, &config);

        let mut muted = before.clone();
        muted.mute_l = true;
        muted.mute_r = true;
        let mute_writes = writes_for_edit(
            RowKind::Playback,
            0,
            &before,
            &muted,
            Some(&snap),
            &mut config,
        );
        assert!(mute_writes.iter().any(|write| matches!(
            write,
            WriteOp::Set {
                ctl: Control::InputMute,
                target: Target::Playback(0),
                value: Value::Bool(true),
            }
        )));

        let mut settings = before.clone();
        settings.settings_stereo.fx_db = -6.0;
        settings.settings_stereo.phase_l = true;
        settings.settings_stereo.phase_r = true;
        settings.settings_stereo.ms_proc = true;
        settings.settings_l = settings.settings_stereo.clone();
        settings.settings_r = settings.settings_stereo.clone();
        let writes = writes_for_edit(
            RowKind::Playback,
            0,
            &before,
            &settings,
            Some(&snap),
            &mut config,
        );
        assert!(writes.iter().any(|write| matches!(
            write,
            WriteOp::Set {
                ctl: Control::InputFxSend,
                target: Target::Playback(0),
                value: Value::Float(db),
            } if (*db + 6.0).abs() < 0.05
        )));
        assert!(writes.iter().any(|write| matches!(
            write,
            WriteOp::Set {
                ctl: Control::InputPhase,
                target: Target::Playback(0),
                value: Value::Bool(true),
            }
        )));
        assert!(writes.iter().any(|write| matches!(
            write,
            WriteOp::Set {
                ctl: Control::InputMsProc,
                target: Target::Playback(0),
                value: Value::Bool(true),
            }
        )));

        apply_writes_locally(&mut snap, &mute_writes);
        let live = live_from_snapshot(RowKind::Playback, 0, &snap, &config);
        assert!(live.mute_l);
        let send = snap.mix_send(6, MixSource::Playback(0));
        assert!((send.db - 0.0).abs() < 0.05);

        let fake = FakeHandle::new();
        fake.set_echo_writes(false);
        let session = open_fake(fake.clone(), fast_opts()).expect("open fake");
        session
            .set_mix(
                6,
                MixSource::Playback(0),
                rme_ucxii::MixSend {
                    db: 0.0,
                    pan: 0,
                    width: 100,
                },
            )
            .unwrap();
        fake.take_outgoing();
        for write in &mute_writes {
            apply_write(&session, write).unwrap();
        }
        let phones = mix_level_reg(6, 20).unwrap();
        assert!(
            fake.written_registers()
                .iter()
                .any(|(reg, val)| *reg == phones && *val == 0),
            "playback mute should clear the mix send"
        );
        session
            .set(Control::InputMute, Target::Playback(0), Value::Bool(false))
            .unwrap();
        let restored = session.snapshot().mix_send(6, MixSource::Playback(0));
        assert!((restored.db - 0.0).abs() < 0.05);

        fake.take_outgoing();
        for write in &writes {
            apply_write(&session, write).unwrap();
        }
        let written = fake.written_registers();
        let fx_l = playback_fx_reg(0, false).unwrap();
        let fx_r = playback_fx_reg(1, true).unwrap();
        assert!(written.iter().any(|(reg, _)| *reg == fx_l));
        assert!(written.iter().any(|(reg, _)| *reg == fx_r));
        let snap = session.snapshot();
        assert!((snap.playbacks[0].fx_send_db + 6.0).abs() < 0.05);
        assert!(snap.playbacks[0].phase);
        assert!(snap.playbacks[0].ms_proc);
        session.close().unwrap();
    }

    fn output_volume_write(channel: u8, db: f32) -> WriteOp {
        WriteOp::Set {
            ctl: Control::OutputVolume,
            target: Target::Output(channel),
            value: Value::Float(db),
        }
    }

    fn output_mute_write(channel: u8, mute: bool) -> WriteOp {
        WriteOp::Set {
            ctl: Control::OutputMute,
            target: Target::Output(channel),
            value: Value::Bool(mute),
        }
    }

    fn stereo_output_snap(left: usize, db: f32) -> UcxiiState {
        let mut snap = UcxiiState::new();
        snap.mix.output_stereo[left] = true;
        snap.mix.output_stereo[left + 1] = true;
        snap.outputs[left].stereo = true;
        snap.outputs[left + 1].stereo = true;
        snap.outputs[left].volume_db = db;
        snap.outputs[left + 1].volume_db = db;
        snap
    }

    #[test]
    fn output_mute_silences_with_volume_and_unmute_restores_it() {
        for (pair, left) in [(0usize, 0u8), (3, 6), (9, 18)] {
            let mut snap = stereo_output_snap(left as usize, -6.0);
            let mut config = MixerConfig::default();
            let before = live_from_snapshot(RowKind::Output, pair, &snap, &config);
            assert!((before.left_db + 6.0).abs() < 0.05);

            let mut muted = before.clone();
            muted.mute_l = true;
            muted.mute_r = true;
            let mute_writes = writes_for_edit(
                RowKind::Output,
                pair,
                &before,
                &muted,
                Some(&snap),
                &mut config,
            );
            assert_eq!(
                mute_writes,
                vec![
                    output_volume_write(left, -65.0),
                    output_volume_write(left + 1, -65.0),
                    output_mute_write(left, true),
                    output_mute_write(left + 1, true),
                ]
            );
            assert!(config.output_mute[left as usize]);
            assert!(config.output_mute[left as usize + 1]);
            assert!((config.output_unmute_db[left as usize] + 6.0).abs() < 0.05);
            assert!((config.output_unmute_db[left as usize + 1] + 6.0).abs() < 0.05);

            apply_writes_locally(&mut snap, &mute_writes);
            let live = live_from_snapshot(RowKind::Output, pair, &snap, &config);
            assert!(live.mute_l);
            assert!((live.left_db + 6.0).abs() < 0.05);
            assert!((snap.outputs[left as usize].volume_db + 65.0).abs() < 0.05);
            assert!((snap.outputs[left as usize + 1].volume_db + 65.0).abs() < 0.05);

            let mut unmuted = live.clone();
            unmuted.mute_l = false;
            unmuted.mute_r = false;
            let unmute_writes = writes_for_edit(
                RowKind::Output,
                pair,
                &live,
                &unmuted,
                Some(&snap),
                &mut config,
            );
            assert_eq!(
                unmute_writes,
                vec![
                    output_volume_write(left, -6.0),
                    output_volume_write(left + 1, -6.0),
                    output_mute_write(left, false),
                    output_mute_write(left + 1, false),
                ]
            );
            apply_writes_locally(&mut snap, &unmute_writes);
            let live = live_from_snapshot(RowKind::Output, pair, &snap, &config);
            assert!(!live.mute_l);
            assert!((live.left_db + 6.0).abs() < 0.05);
            assert!((snap.outputs[left as usize].volume_db + 6.0).abs() < 0.05);
        }
    }

    #[test]
    fn output_mute_survives_restart_from_saved_unmute_level() {
        let mut snap = stereo_output_snap(6, -65.0);
        snap.outputs[6].mute = true;
        snap.outputs[7].mute = true;
        let mut config = MixerConfig::default();
        config.output_mute[6] = true;
        config.output_mute[7] = true;
        config.output_unmute_db[6] = -6.0;
        config.output_unmute_db[7] = -6.0;
        let live = live_from_snapshot(RowKind::Output, 3, &snap, &config);
        assert!(live.mute_l);
        assert!((live.left_db + 6.0).abs() < 0.05);

        let mut unmuted = live.clone();
        unmuted.mute_l = false;
        unmuted.mute_r = false;
        let writes = writes_for_edit(
            RowKind::Output,
            3,
            &live,
            &unmuted,
            Some(&snap),
            &mut config,
        );
        assert_eq!(
            writes,
            vec![
                output_volume_write(6, -6.0),
                output_volume_write(7, -6.0),
                output_mute_write(6, false),
                output_mute_write(7, false),
            ]
        );
    }

    #[test]
    fn muted_output_fader_move_keeps_card_silent() {
        let mut snap = stereo_output_snap(6, -6.0);
        let mut config = MixerConfig::default();
        let before = live_from_snapshot(RowKind::Output, 3, &snap, &config);
        let mut muted = before.clone();
        muted.mute_l = true;
        muted.mute_r = true;
        let mute_writes = writes_for_edit(
            RowKind::Output,
            3,
            &before,
            &muted,
            Some(&snap),
            &mut config,
        );
        apply_writes_locally(&mut snap, &mute_writes);
        let live = live_from_snapshot(RowKind::Output, 3, &snap, &config);

        let mut moved = live.clone();
        moved.left_db = -12.0;
        let writes = writes_for_edit(RowKind::Output, 3, &live, &moved, Some(&snap), &mut config);
        assert!(writes.is_empty());
        assert!((config.output_unmute_db[6] + 12.0).abs() < 0.05);
        assert!((snap.outputs[6].volume_db + 65.0).abs() < 0.05);

        let fake = FakeHandle::new();
        fake.set_echo_writes(false);
        let session = open_fake(fake.clone(), fast_opts()).expect("open fake");
        session
            .set(Control::OutputVolume, Target::Output(6), Value::Float(-6.0))
            .unwrap();
        session
            .set(Control::OutputVolume, Target::Output(7), Value::Float(-6.0))
            .unwrap();
        fake.take_outgoing();
        for write in &mute_writes {
            apply_write(&session, write).unwrap();
        }
        let vol_l = rme_ucxii::ctl_to_reg(Control::OutputVolume, Target::Output(6)).unwrap();
        let vol_r = rme_ucxii::ctl_to_reg(Control::OutputVolume, Target::Output(7)).unwrap();
        let mute_l = rme_ucxii::ctl_to_reg(Control::OutputMute, Target::Output(6)).unwrap();
        let mute_r = rme_ucxii::ctl_to_reg(Control::OutputMute, Target::Output(7)).unwrap();
        let written = fake.written_registers();
        let inf = (-650i16) as u16;
        assert!(written
            .iter()
            .any(|(reg, val)| *reg == vol_l && *val == inf));
        assert!(written
            .iter()
            .any(|(reg, val)| *reg == vol_r && *val == inf));
        assert!(written.iter().any(|(reg, val)| *reg == mute_l && *val == 1));
        assert!(written.iter().any(|(reg, val)| *reg == mute_r && *val == 1));
        session.close().unwrap();
    }

    #[test]
    fn mono_output_mute_silences_only_the_clicked_side() {
        let mut snap = UcxiiState::new();
        snap.outputs[0].stereo = false;
        snap.outputs[1].stereo = false;
        snap.outputs[0].volume_db = -6.0;
        snap.outputs[1].volume_db = -9.0;
        let mut config = MixerConfig::default();
        config.output_stereo[0] = false;
        let before = live_from_snapshot(RowKind::Output, 0, &snap, &config);
        let mut after = before.clone();
        after.stereo = false;
        after.mute_r = true;
        let writes = writes_for_edit(
            RowKind::Output,
            0,
            &before,
            &after,
            Some(&snap),
            &mut config,
        );
        assert_eq!(
            writes,
            vec![output_volume_write(1, -65.0), output_mute_write(1, true)]
        );
        assert!(!config.output_mute[0]);
        assert!(config.output_mute[1]);
        assert!((config.output_unmute_db[1] + 9.0).abs() < 0.05);
    }

    #[test]
    fn clock_hardware_snapshot_and_local_write() {
        let mut snap = UcxiiState::new();
        let source = rme_ucxii::ctl_to_reg(Control::ClockSource, Target::Global).unwrap();
        let rate = rme_ucxii::ctl_to_reg(Control::ClockSamplerate, Target::Global).unwrap();
        let wck = rme_ucxii::ctl_to_reg(Control::ClockWckOut, Target::Global).unwrap();
        let optical = rme_ucxii::ctl_to_reg(Control::HardwareOpticalOut, Target::Global).unwrap();
        let cc_mode = rme_ucxii::ctl_to_reg(Control::HardwareCcMode, Target::Global).unwrap();
        snap.registers.insert(source, 2);
        snap.registers.insert(rate, 2);
        snap.registers.insert(wck, 1);
        snap.registers.insert(optical, 1);
        snap.registers.insert(cc_mode, 1);
        snap.sample_rate = 48000;
        snap.rebuild_ui();
        let live = clock_hardware_from_snapshot(&snap);
        assert_eq!(live.clock_source, 2);
        assert_eq!(live.sample_rate, 48000);
        assert!(live.wck_out);
        assert_eq!(live.optical_out, 1);
        assert!(live.cc_mode);

        let mut after = live.clone();
        after.clock_source = 0;
        after.wck_out = false;
        after.cc_mode = false;
        after.sample_rate = 44100;
        let writes = writes_for_clock_hardware(&live, &after);
        assert_eq!(
            writes,
            vec![
                WriteOp::Set {
                    ctl: Control::ClockSource,
                    target: Target::Global,
                    value: Value::Enum(0),
                },
                WriteOp::Set {
                    ctl: Control::ClockWckOut,
                    target: Target::Global,
                    value: Value::Bool(false),
                },
            ]
        );
        apply_writes_locally(&mut snap, &writes);
        let painted = clock_hardware_from_snapshot(&snap);
        assert_eq!(painted.clock_source, 0);
        assert!(!painted.wck_out);
        assert!(painted.cc_mode);
        assert_eq!(painted.sample_rate, 48000);
        let _ = ClockHardwareLive::default();
    }

    #[test]
    fn reverb_echo_snapshot_and_local_write() {
        let mut snap = UcxiiState::new();
        snap.registers.insert(
            rme_ucxii::ctl_to_reg(Control::Reverb, Target::Global).unwrap(),
            1,
        );
        snap.registers.insert(
            rme_ucxii::ctl_to_reg(Control::ReverbType, Target::Global).unwrap(),
            12,
        );
        snap.registers.insert(
            rme_ucxii::ctl_to_reg(Control::ReverbRoomscale, Target::Global).unwrap(),
            150,
        );
        snap.registers.insert(
            rme_ucxii::ctl_to_reg(Control::ReverbVolume, Target::Global).unwrap(),
            (-120i16) as u16 as i16,
        );
        snap.registers.insert(
            rme_ucxii::ctl_to_reg(Control::Echo, Target::Global).unwrap(),
            1,
        );
        snap.registers.insert(
            rme_ucxii::ctl_to_reg(Control::EchoDelay, Target::Global).unwrap(),
            250,
        );
        snap.registers.insert(
            rme_ucxii::ctl_to_reg(Control::EchoHighcut, Target::Global).unwrap(),
            3,
        );
        snap.rebuild_ui();
        let live = reverb_echo_from_snapshot(&snap);
        assert!(live.reverb);
        assert_eq!(live.reverb_type, 12);
        assert!(live.attack_enabled());
        assert!(live.hold_enabled());
        assert!(!live.roomscale_enabled());
        assert!(!live.time_enabled());
        assert!((live.roomscale - 1.50).abs() < 1e-5);
        assert!((live.volume_db + 12.0).abs() < 1e-5);
        assert!(live.echo);
        assert!((live.delay - 0.250).abs() < 1e-5);
        assert_eq!(live.echo_highcut, 3);

        let mut after = live.clone();
        after.reverb = false;
        after.volume_db = -6.0;
        after.echo_highcut = 1;
        after.delay = 0.500;
        let writes = writes_for_reverb_echo(&live, &after);
        assert_eq!(
            writes,
            vec![
                WriteOp::Set {
                    ctl: Control::Reverb,
                    target: Target::Global,
                    value: Value::Bool(false),
                },
                WriteOp::Set {
                    ctl: Control::ReverbVolume,
                    target: Target::Global,
                    value: Value::Float(-6.0),
                },
                WriteOp::Set {
                    ctl: Control::EchoDelay,
                    target: Target::Global,
                    value: Value::Float(0.500),
                },
                WriteOp::Set {
                    ctl: Control::EchoHighcut,
                    target: Target::Global,
                    value: Value::Enum(1),
                },
            ]
        );
        apply_writes_locally(&mut snap, &writes);
        let painted = reverb_echo_from_snapshot(&snap);
        assert!(!painted.reverb);
        assert!((painted.volume_db + 6.0).abs() < 1e-5);
        assert!((painted.delay - 0.500).abs() < 1e-5);
        assert_eq!(painted.echo_highcut, 1);
        let _ = ReverbEchoLive::default();
    }

    #[test]
    fn reverb_type_sensitivity_matches_gtk() {
        let mut live = ReverbEchoLive::default();
        live.reverb_type = 0;
        assert!(live.roomscale_enabled());
        assert!(!live.attack_enabled());
        assert!(!live.hold_enabled());
        assert!(!live.time_enabled());
        live.reverb_type = 12;
        assert!(!live.roomscale_enabled());
        assert!(live.attack_enabled());
        assert!(live.hold_enabled());
        assert!(live.release_enabled());
        assert!(!live.time_enabled());
        live.reverb_type = 13;
        assert!(!live.attack_enabled());
        assert!(live.hold_enabled());
        assert!(live.release_enabled());
        live.reverb_type = 14;
        assert!(!live.hold_enabled());
        assert!(live.time_enabled());
        assert!(live.highdamp_enabled());
        assert!(!live.roomscale_enabled());
    }

    #[test]
    fn control_room_snapshot_and_local_write() {
        let mut snap = UcxiiState::new();
        snap.output_names[0] = "Analog 1".into();
        snap.output_names[1] = "Analog 2".into();
        snap.output_names[6] = "Phones 7".into();
        snap.output_names[7] = "Phones 8".into();
        snap.registers.insert(
            rme_ucxii::ctl_to_reg(Control::CtlroomMainOut, Target::Global).unwrap(),
            3,
        );
        snap.registers.insert(
            rme_ucxii::ctl_to_reg(Control::CtlroomMainMono, Target::Global).unwrap(),
            1,
        );
        snap.registers.insert(
            rme_ucxii::ctl_to_reg(Control::CtlroomMuteEnable, Target::Global).unwrap(),
            1,
        );
        snap.registers.insert(
            rme_ucxii::ctl_to_reg(Control::CtlroomDimReduction, Target::Global).unwrap(),
            (-200i16) as u16 as i16,
        );
        snap.registers.insert(
            rme_ucxii::ctl_to_reg(Control::CtlroomDim, Target::Global).unwrap(),
            1,
        );
        snap.registers.insert(
            rme_ucxii::ctl_to_reg(Control::CtlroomRecallVolume, Target::Global).unwrap(),
            (-120i16) as u16 as i16,
        );
        snap.rebuild_ui();
        let live = control_room_from_snapshot(&snap);
        assert_eq!(live.main_out, 3);
        assert!(live.main_mono);
        assert!(live.mute_enable);
        assert!((live.dim_reduction_db + 20.0).abs() < 1e-5);
        assert!(live.dim);
        assert!((live.recall_volume_db + 12.0).abs() < 1e-5);

        let labels = main_out_labels(Some(&snap));
        assert_eq!(labels.len(), 11);
        assert_eq!(labels[0], "Analog 1/2");
        assert_eq!(labels[3], "Phones 7/8");
        assert_eq!(labels[10], "None");
        assert_eq!(main_out_index(-1), 10);
        assert_eq!(main_out_value(10), -1);
        assert_eq!(main_out_value(3), 3);

        let mut after = live.clone();
        after.main_out = -1;
        after.main_mono = false;
        after.dim = false;
        after.dim_reduction_db = -6.0;
        after.recall_volume_db = -3.5;
        let writes = writes_for_control_room(&live, &after);
        assert_eq!(
            writes,
            vec![
                WriteOp::Set {
                    ctl: Control::CtlroomMainOut,
                    target: Target::Global,
                    value: Value::Enum(-1),
                },
                WriteOp::Set {
                    ctl: Control::CtlroomMainMono,
                    target: Target::Global,
                    value: Value::Bool(false),
                },
                WriteOp::Set {
                    ctl: Control::CtlroomDimReduction,
                    target: Target::Global,
                    value: Value::Float(-6.0),
                },
                WriteOp::Set {
                    ctl: Control::CtlroomDim,
                    target: Target::Global,
                    value: Value::Bool(false),
                },
                WriteOp::Set {
                    ctl: Control::CtlroomRecallVolume,
                    target: Target::Global,
                    value: Value::Float(-3.5),
                },
            ]
        );
        apply_writes_locally(&mut snap, &writes);
        let painted = control_room_from_snapshot(&snap);
        assert_eq!(painted.main_out, -1);
        assert!(!painted.main_mono);
        assert!(painted.mute_enable);
        assert!(!painted.dim);
        assert!((painted.dim_reduction_db + 6.0).abs() < 1e-5);
        assert!((painted.recall_volume_db + 3.5).abs() < 1e-5);
        let _ = ControlRoomLive::default();
    }

    #[test]
    fn room_eq_reads_dump_and_writes_locally() {
        let mut snap = UcxiiState::new();
        let read = rme_ucxii::map::ROOMEQ_READ_BASE + (2 << 5);
        snap.registers.insert(read + 1, 1);
        snap.registers.insert(read + 3, 15);
        snap.registers.insert(read + 4, 80);
        snap.registers.insert(read, 12);
        let live = room_eq_from_snapshot(&snap);
        assert!(live.outputs[2].enabled);
        assert!((live.outputs[2].bands[0].gain_db - 1.5).abs() < 1e-5);
        assert_eq!(live.outputs[2].bands[0].freq, 80);
        assert!((live.outputs[2].delay_s - 0.12).abs() < 1e-5);

        let mut after = live.clone();
        after.outputs[2].enabled = false;
        after.outputs[2].bands[0].gain_db = -3.0;
        let writes = writes_for_room_eq(&live, &after);
        apply_writes_locally(&mut snap, &writes);
        let painted = room_eq_from_snapshot(&snap);
        assert!(!painted.outputs[2].enabled);
        assert!((painted.outputs[2].bands[0].gain_db + 3.0).abs() < 1e-5);
        assert_eq!(writes.len(), 2);
        let _ = RoomEqLive::default();
    }

    #[test]
    fn room_eq_delay_slider_maps_ms_onto_crate_float() {
        assert!((room_eq_delay_ms(0.12) - 0.12).abs() < 1e-5);
        assert!((room_eq_delay_s_from_ms(42.0) - 42.0).abs() < 1e-5);
        let mut live = RoomEqChannelLive::default();
        live.delay_s = 42.5;
        let clamped = clamp_room_eq_channel(live.clone());
        assert!((clamped.delay_s - 42.0).abs() < 1e-5);
        live.delay_s = 6.06;
        let kept = clamp_room_eq_channel(live);
        assert!((kept.delay_s - 6.06).abs() < 1e-5);
        let scale = rme_ucxii::scale_for(Control::RoomEqDelay).unwrap();
        assert!((scale - 0.01).abs() < 1e-6);
        assert_eq!(rme_ucxii::to_fixed(6.06, scale), 606);
        assert!((rme_ucxii::from_fixed(606, scale) - 6.06).abs() < 1e-5);
        assert_eq!(rme_ucxii::to_fixed(0.01, scale), 1);

        let mut snap = UcxiiState::new();
        let read = rme_ucxii::map::ROOMEQ_READ_BASE + (2 << 5);
        snap.registers.insert(read, 1);
        let live = room_eq_from_snapshot(&snap);
        assert!((live.outputs[2].delay_s - 0.01).abs() < 1e-5);
        let mut after = live.clone();
        after.outputs[2].delay_s = 6.06;
        let writes = writes_for_room_eq(&live, &after);
        apply_writes_locally(&mut snap, &writes);
        assert_eq!(snap.registers.get(&read).copied(), Some(606));
        let painted = room_eq_from_snapshot(&snap);
        assert!((painted.outputs[2].delay_s - 6.06).abs() < 1e-5);
    }

    #[test]
    fn room_eq_missing_dump_keeps_saved_values() {
        let snap = UcxiiState::new();
        let mut saved_live = RoomEqLive::default();
        saved_live.outputs[2].enabled = true;
        saved_live.outputs[2].bands[0].gain_db = -3.0;
        saved_live.outputs[2].bands[0].freq = 80;
        let saved = saved_from_room_eq(&saved_live);
        let (live, missing) = room_eq_restore(&snap, Some(&saved));
        assert!(missing);
        assert!(live.outputs[2].enabled);
        assert!((live.outputs[2].bands[0].gain_db + 3.0).abs() < 1e-5);
        assert_eq!(live.outputs[2].bands[0].freq, 80);

        let mut dumped = UcxiiState::new();
        let read = rme_ucxii::ROOMEQ_READ_BASE + (2 << 5);
        dumped.registers.insert(read + 1, 0);
        dumped.registers.insert(read + 3, 15);
        dumped.registers.insert(read + 4, 200);
        let (from_dump, _) = room_eq_restore(&dumped, Some(&saved));
        assert!(!from_dump.outputs[2].enabled);
        assert!((from_dump.outputs[2].bands[0].gain_db - 1.5).abs() < 1e-5);
        assert_eq!(from_dump.outputs[2].bands[0].freq, 200);

        let mut invalid = UcxiiState::new();
        invalid.registers.insert(read + 1, 50);
        saved_live.outputs[2].enabled = false;
        let saved_off = saved_from_room_eq(&saved_live);
        let (kept_off, missing_enable) = room_eq_restore(&invalid, Some(&saved_off));
        assert!(missing_enable);
        assert!(!kept_off.outputs[2].enabled);
    }

    #[test]
    fn saved_playback_mix_paints_before_the_card_dump() {
        let mut config = MixerConfig::default();
        config.submix = 6;
        let mut playback = vec![vec![SavedSend::default(); 20]; 20];
        playback[6][0] = SavedSend {
            db: -4.5,
            pan: 10,
            width: 100,
        };
        playback[6][1] = SavedSend {
            db: -4.5,
            pan: 10,
            width: 100,
        };
        config.routing = Some(SavedRouting {
            input: None,
            playback: Some(playback),
        });
        let live = live_from_config(RowKind::Playback, 0, &config);
        assert!((live.left_db + 4.5).abs() < 0.05);
        assert_eq!(live.balance, 10);

        let snap = UcxiiState::new();
        let mut from_card = live_from_snapshot(RowKind::Playback, 0, &snap, &config);
        keep_saved_playback_mix(&mut from_card, 0, &config);
        assert!((from_card.left_db + 4.5).abs() < 0.05);
        assert_eq!(from_card.balance, 10);
    }
}

use std::time::{Duration, Instant};

use rme_ucxii::map::{ctl_to_reg, Control, Target, REFRESH_REG};
use rme_ucxii::state::{ConnectionState, Event, MeterDemand, MixSource};
use rme_ucxii::transport::{encode_register_dump, FakeHandle};
use rme_ucxii::{open_fake, MixSend, SessionOptions, Value};

fn fast_opts() -> SessionOptions {
    SessionOptions {
        heartbeat_interval: Duration::from_millis(40),
        meter_interval: Duration::from_millis(30),
        refresh_timeout: Duration::from_millis(500),
        dump_settle: Duration::from_millis(30),
        reconnect: true,
        restore: Default::default(),
    }
}

fn wait_until(mut pred: impl FnMut() -> bool, ms: u64) -> bool {
    let deadline = Instant::now() + Duration::from_millis(ms);
    while Instant::now() < deadline {
        if pred() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    pred()
}

#[test]
fn refresh_dump_fills_snapshot() {
    let fake = FakeHandle::new();
    fake.set_register(ctl_to_reg(Control::InputMute, Target::Input(0)).unwrap(), 1);
    fake.set_register(
        ctl_to_reg(Control::InputGain, Target::Input(0)).unwrap(),
        120,
    );
    let session = open_fake(fake.clone(), fast_opts()).expect("open fake");
    let snap = session.snapshot();
    assert!(snap.connected);
    assert_eq!(
        snap.raw(ctl_to_reg(Control::InputMute, Target::Input(0)).unwrap()),
        Some(1)
    );
    assert_eq!(
        snap.raw(ctl_to_reg(Control::InputGain, Target::Input(0)).unwrap()),
        Some(120)
    );
    assert!(snap.inputs[0].mute);
    assert_eq!(snap.inputs[0].gain_db, Some(12.0));
    session.close().unwrap();
}

#[test]
fn restore_hints_reapplied_after_refresh() {
    let fake = FakeHandle::new();
    fake.set_register(
        ctl_to_reg(Control::InputGain, Target::Input(0)).unwrap(),
        50,
    );
    let mut input_names: [String; 20] = Default::default();
    input_names[0] = "HintMic".into();
    let mut playback_stereo = [true; 20];
    playback_stereo[0] = false;
    playback_stereo[1] = false;
    let mut opts = fast_opts();
    opts.restore = rme_ucxii::RestoreHint {
        playback_stereo: Some(playback_stereo),
        input_names: Some(input_names),
        ..Default::default()
    };
    let session = open_fake(fake.clone(), opts).expect("open fake");
    let snap = session.snapshot();
    assert_eq!(snap.inputs[0].name, "HintMic");
    assert!(!snap.playbacks[0].stereo);
    assert_eq!(snap.inputs[0].gain_db, Some(5.0));

    fake.inject_register(
        ctl_to_reg(Control::InputGain, Target::Input(0)).unwrap(),
        80,
    );
    assert!(wait_until(
        || session.snapshot().inputs[0].gain_db == Some(8.0),
        500
    ));
    session.refresh().unwrap();
    assert!(wait_until(
        || {
            let s = session.snapshot();
            s.inputs[0].name == "HintMic" && !s.playbacks[0].stereo
        },
        500
    ));
    session.close().unwrap();
}

#[test]
fn register_change_emits_event() {
    let fake = FakeHandle::new();
    let session = open_fake(fake.clone(), fast_opts()).expect("open fake");
    let rx = session.subscribe();
    let reg = ctl_to_reg(Control::OutputMute, Target::Output(1)).unwrap();
    fake.inject_register(reg, 1);
    let mut saw = false;
    let deadline = Instant::now() + Duration::from_millis(500);
    while Instant::now() < deadline {
        if let Ok(Event::Register { control, raw, .. }) = rx.recv_timeout(Duration::from_millis(50))
        {
            if control == Control::OutputMute && raw == 1 {
                saw = true;
                break;
            }
        }
    }
    assert!(saw, "expected OutputMute event");
    session.close().unwrap();
}

#[test]
fn meter_demand_starts_and_stops_subid_2() {
    let fake = FakeHandle::new();
    let session = open_fake(fake.clone(), fast_opts()).expect("open fake");
    fake.take_outgoing();
    std::thread::sleep(Duration::from_millis(120));
    assert_eq!(fake.meter_requests(), 0, "no meter poll without demand");
    assert!(
        fake.heartbeat_writes() > 0,
        "heartbeat 0x3F00 must run while connected"
    );

    session
        .set_meter_demand(MeterDemand {
            channel_meters: true,
            ..MeterDemand::default()
        })
        .unwrap();
    fake.take_outgoing();
    assert!(wait_until(|| fake.meter_requests() > 0, 400));

    session.set_meter_demand(MeterDemand::default()).unwrap();
    fake.take_outgoing();
    std::thread::sleep(Duration::from_millis(150));
    assert_eq!(
        fake.meter_requests(),
        0,
        "meter poll stops when demand is empty"
    );
    session.close().unwrap();
}

#[test]
fn set_output_volume_updates_snapshot_before_echo() {
    let fake = FakeHandle::new();
    fake.set_echo_writes(false);
    let session = open_fake(fake.clone(), fast_opts()).expect("open fake");
    session
        .set(Control::OutputVolume, Target::Output(6), Value::Float(-6.0))
        .unwrap();
    let snap = session.snapshot();
    let reg = ctl_to_reg(Control::OutputVolume, Target::Output(6)).unwrap();
    assert_eq!(snap.raw(reg), Some(-60));
    assert_eq!(snap.outputs[6].volume_db, -6.0);
    session.close().unwrap();
}

#[test]
fn set_output_pan_updates_snapshot_before_echo() {
    let fake = FakeHandle::new();
    fake.set_echo_writes(false);
    let session = open_fake(fake.clone(), fast_opts()).expect("open fake");
    session
        .set(Control::OutputPan, Target::Output(0), Value::Int(-40))
        .unwrap();
    session
        .set(Control::OutputPan, Target::Output(1), Value::Int(-40))
        .unwrap();
    let snap = session.snapshot();
    let left = ctl_to_reg(Control::OutputPan, Target::Output(0)).unwrap();
    let right = ctl_to_reg(Control::OutputPan, Target::Output(1)).unwrap();
    assert_eq!(left, 0x0501);
    assert_eq!(right, 0x0541);
    assert_eq!(snap.raw(left), Some(-40));
    assert_eq!(snap.raw(right), Some(-40));
    assert_eq!(snap.outputs[0].pan, -40);
    assert_eq!(snap.outputs[1].pan, -40);
    session.close().unwrap();
}

#[test]
fn set_input_gain_updates_snapshot_before_echo() {
    let fake = FakeHandle::new();
    fake.set_echo_writes(false);
    let session = open_fake(fake.clone(), fast_opts()).expect("open fake");
    session
        .set(Control::InputGain, Target::Input(0), Value::Float(12.0))
        .unwrap();
    let snap = session.snapshot();
    let reg = ctl_to_reg(Control::InputGain, Target::Input(0)).unwrap();
    assert_eq!(snap.raw(reg), Some(120));
    assert_eq!(snap.inputs[0].gain_db, Some(12.0));
    session.close().unwrap();
}

#[test]
fn set_input_dynamics_updates_snapshot_before_echo() {
    let fake = FakeHandle::new();
    fake.set_echo_writes(false);
    let session = open_fake(fake.clone(), fast_opts()).expect("open fake");
    session
        .set(Control::Dynamics, Target::Input(0), Value::Bool(true))
        .unwrap();
    let snap = session.snapshot();
    let reg = ctl_to_reg(Control::Dynamics, Target::Input(0)).unwrap();
    assert_eq!(snap.raw(reg), Some(1));
    assert!(snap.inputs[0].fx.dynamics);
    session.close().unwrap();
}

#[test]
fn stale_dynamics_read_does_not_clear_local_toggle() {
    let fake = FakeHandle::new();
    fake.set_echo_writes(false);
    let session = open_fake(fake.clone(), fast_opts()).expect("open fake");
    let reg = ctl_to_reg(Control::Dynamics, Target::Input(0)).unwrap();
    session
        .set(Control::Dynamics, Target::Input(0), Value::Bool(true))
        .unwrap();
    fake.inject_register(reg, 0);
    std::thread::sleep(Duration::from_millis(40));
    assert!(
        session.snapshot().inputs[0].fx.dynamics,
        "stale Dynamics read must not flip the local toggle back"
    );
    fake.inject_register(reg, 1);
    assert!(wait_until(|| session.snapshot().inputs[0].fx.dynamics, 500));
    fake.inject_register(reg, 0);
    assert!(wait_until(
        || !session.snapshot().inputs[0].fx.dynamics,
        500
    ));
    session.close().unwrap();
}

#[test]
fn stale_clock_read_does_not_restore_previous_source() {
    let fake = FakeHandle::new();
    fake.set_echo_writes(false);
    fake.set_register(ctl_to_reg(Control::ClockSource, Target::Global).unwrap(), 0);
    let session = open_fake(fake.clone(), fast_opts()).expect("open fake");
    let reg = ctl_to_reg(Control::ClockSource, Target::Global).unwrap();
    session
        .set(Control::ClockSource, Target::Global, Value::Enum(2))
        .unwrap();
    fake.inject_register(reg, 0);
    std::thread::sleep(Duration::from_millis(40));
    assert_eq!(
        session.snapshot().globals.clock_source,
        2,
        "stale clock read must not restore the previous source"
    );
    fake.inject_register(reg, 2);
    assert!(wait_until(
        || session.snapshot().globals.clock_source == 2,
        500
    ));
    fake.inject_register(reg, 4);
    assert!(wait_until(
        || session.snapshot().globals.clock_source == 4,
        500
    ));
    session.close().unwrap();
}

#[test]
fn stale_reverb_read_does_not_restore_previous_volume() {
    let fake = FakeHandle::new();
    fake.set_echo_writes(false);
    fake.set_register(
        ctl_to_reg(Control::ReverbVolume, Target::Global).unwrap(),
        0,
    );
    let session = open_fake(fake.clone(), fast_opts()).expect("open fake");
    let reg = ctl_to_reg(Control::ReverbVolume, Target::Global).unwrap();
    session
        .set(Control::ReverbVolume, Target::Global, Value::Float(-12.0))
        .unwrap();
    fake.inject_register(reg, 0);
    std::thread::sleep(Duration::from_millis(40));
    assert!(
        (session.snapshot().globals.reverb_volume_db + 12.0).abs() < 0.05,
        "stale reverb read must not restore the previous volume"
    );
    fake.inject_register(reg, (-120i16) as u16);
    assert!(wait_until(
        || (session.snapshot().globals.reverb_volume_db + 12.0).abs() < 0.05,
        500
    ));
    fake.inject_register(reg, (-60i16) as u16);
    assert!(wait_until(
        || (session.snapshot().globals.reverb_volume_db + 6.0).abs() < 0.05,
        500
    ));
    session.close().unwrap();
}

#[test]
fn stale_room_eq_dump_does_not_restore_previous_enable() {
    let fake = FakeHandle::new();
    fake.set_echo_writes(false);
    let write = ctl_to_reg(Control::RoomEq, Target::Output(2)).unwrap();
    let read = rme_ucxii::roomeq_read_reg(write).unwrap();
    fake.set_register(read, 0);
    let session = open_fake(fake.clone(), fast_opts()).expect("open fake");
    session
        .set(Control::RoomEq, Target::Output(2), Value::Bool(true))
        .unwrap();
    assert_eq!(session.snapshot().raw(write), Some(1));
    assert_eq!(session.snapshot().raw(read), Some(1));
    fake.inject_register(read, 0);
    std::thread::sleep(Duration::from_millis(40));
    assert_eq!(
        session.snapshot().raw(read),
        Some(1),
        "stale Room EQ dump must not restore the previous enable"
    );
    fake.inject_register(read, 1);
    assert!(wait_until(|| session.snapshot().raw(read) == Some(1), 500));
    fake.inject_register(read, 0);
    assert!(wait_until(|| session.snapshot().raw(read) == Some(0), 500));
    session.close().unwrap();
}

#[test]
fn playback_mute_clears_sends_and_unmute_restores_them() {
    let fake = FakeHandle::new();
    fake.set_echo_writes(false);
    let session = open_fake(fake.clone(), fast_opts()).expect("open fake");
    session
        .set_mix(
            6,
            MixSource::Playback(0),
            MixSend {
                db: 0.0,
                pan: 0,
                width: 100,
            },
        )
        .unwrap();
    session
        .set(Control::InputMute, Target::Playback(0), Value::Bool(true))
        .unwrap();
    assert!(session.snapshot().playbacks[0].mute);
    let muted = fake.written_registers();
    let phones = rme_ucxii::map::mix_level_reg(6, 20).unwrap();
    assert!(muted.iter().any(|(reg, val)| *reg == phones && *val == 0));
    session
        .set(Control::InputMute, Target::Playback(0), Value::Bool(false))
        .unwrap();
    assert!(!session.snapshot().playbacks[0].mute);
    let send = session.snapshot().mix_send(6, MixSource::Playback(0));
    assert!((send.db - 0.0).abs() < 0.05);
    session.close().unwrap();
}

#[test]
fn playback_fx_phase_and_ms_update_snapshot_before_echo() {
    let fake = FakeHandle::new();
    fake.set_echo_writes(false);
    let session = open_fake(fake.clone(), fast_opts()).expect("open fake");
    session
        .set(
            Control::InputFxSend,
            Target::Playback(0),
            Value::Float(-9.0),
        )
        .unwrap();
    session
        .set(Control::InputPhase, Target::Playback(0), Value::Bool(true))
        .unwrap();
    session
        .set(Control::InputMsProc, Target::Playback(0), Value::Bool(true))
        .unwrap();
    let snap = session.snapshot();
    assert!((snap.playbacks[0].fx_send_db + 9.0).abs() < 0.05);
    assert!(snap.playbacks[0].phase);
    assert!(snap.playbacks[0].ms_proc);
    let written = fake.written_registers();
    assert!(written
        .iter()
        .any(|(reg, _)| *reg == rme_ucxii::map::playback_fx_reg(0, false).unwrap()));
    session.close().unwrap();
}

#[test]
fn set_input_toggles_and_reflevel_update_snapshot_before_echo() {
    let fake = FakeHandle::new();
    fake.set_echo_writes(false);
    let session = open_fake(fake.clone(), fast_opts()).expect("open fake");

    session
        .set(Control::InputMute, Target::Input(0), Value::Bool(true))
        .unwrap();
    session
        .set(Control::Input48v, Target::Input(0), Value::Bool(true))
        .unwrap();
    session
        .set(Control::Eq, Target::Input(0), Value::Bool(true))
        .unwrap();
    session
        .set(Control::Lowcut, Target::Input(0), Value::Bool(true))
        .unwrap();
    session
        .set(Control::Autolevel, Target::Input(0), Value::Bool(true))
        .unwrap();
    session
        .set(Control::InputReflevel, Target::Input(2), Value::Int(1))
        .unwrap();
    session
        .set(Control::OutputMute, Target::Output(0), Value::Bool(true))
        .unwrap();
    session.set_stereo(false, 0, true).unwrap();

    let snap = session.snapshot();
    assert!(snap.inputs[0].mute);
    assert_eq!(snap.inputs[0].phantom_48v, Some(true));
    assert!(snap.inputs[0].fx.eq);
    assert!(snap.inputs[0].fx.lowcut);
    assert!(snap.inputs[0].fx.autolevel);
    assert_eq!(snap.inputs[2].reflevel, Some(1));
    assert!(snap.outputs[0].mute);
    assert!(snap.inputs[0].stereo);
    assert!(snap.inputs[1].stereo);
    session.close().unwrap();
}

#[test]
fn set_gain_writes_hardware_and_echo_updates_model() {
    let fake = FakeHandle::new();
    let session = open_fake(fake.clone(), fast_opts()).expect("open fake");
    session
        .set(Control::InputGain, Target::Input(0), Value::Float(12.0))
        .unwrap();
    let reg = ctl_to_reg(Control::InputGain, Target::Input(0)).unwrap();
    assert!(wait_until(|| session.snapshot().raw(reg) == Some(120), 500));
    session.close().unwrap();
}

#[test]
fn flag_gate_rejects_gain_on_spdif() {
    let fake = FakeHandle::new();
    let session = open_fake(fake.clone(), fast_opts()).expect("open fake");
    let err = session
        .set(Control::InputGain, Target::Input(8), Value::Float(1.0))
        .unwrap_err();
    assert!(matches!(err, rme_ucxii::Error::FlagGate));
    session.close().unwrap();
}

#[test]
fn mix_write_and_name_packing() {
    let fake = FakeHandle::new();
    let session = open_fake(fake.clone(), fast_opts()).expect("open fake");
    session
        .set_mix(
            0,
            MixSource::Input(0),
            MixSend {
                db: -6.0,
                pan: 0,
                width: 100,
            },
        )
        .unwrap();
    session.set_name(Target::Input(0), "Vocal").unwrap();
    assert!(wait_until(
        || session.snapshot().input_names[0].starts_with("Vocal"),
        500
    ));
    session.close().unwrap();
}

#[test]
fn disconnect_reconnect_refresh_and_restore_meter_demand() {
    let fake = FakeHandle::new();
    let session = open_fake(fake.clone(), fast_opts()).expect("open fake");
    let rx = session.subscribe();
    session
        .set_meter_demand(MeterDemand {
            channel_meters: true,
            ..MeterDemand::default()
        })
        .unwrap();

    fake.disconnect();
    let mut saw_disc = false;
    let deadline = Instant::now() + Duration::from_millis(800);
    while Instant::now() < deadline {
        if let Ok(Event::Connection(ConnectionState::Disconnected)) =
            rx.recv_timeout(Duration::from_millis(50))
        {
            saw_disc = true;
            break;
        }
    }
    assert!(saw_disc);

    fake.take_outgoing();
    fake.reconnect();
    let mut saw_conn = false;
    let deadline = Instant::now() + Duration::from_millis(1500);
    while Instant::now() < deadline {
        if let Ok(Event::Connection(ConnectionState::Connected)) =
            rx.recv_timeout(Duration::from_millis(50))
        {
            saw_conn = true;
            break;
        }
    }
    assert!(saw_conn, "expected reconnect");
    assert!(wait_until(
        || {
            fake.written_registers()
                .iter()
                .any(|(r, v)| *r == REFRESH_REG && *v == 0x67cd)
        },
        800
    ));
    fake.take_outgoing();
    assert!(wait_until(|| fake.meter_requests() > 0, 500));
    session.close().unwrap();
}

#[test]
fn reconnect_disabled_leaves_session_down() {
    let fake = FakeHandle::new();
    let mut opts = fast_opts();
    opts.reconnect = false;
    let session = open_fake(fake.clone(), opts).expect("open fake");
    fake.disconnect();
    assert!(wait_until(
        || session.snapshot().connection == ConnectionState::Disconnected
            && !session.snapshot().connected,
        800
    ));
    fake.reconnect();
    std::thread::sleep(Duration::from_millis(150));
    let snap = session.snapshot();
    assert!(!snap.connected);
    assert_eq!(snap.connection, ConnectionState::Disconnected);
    session.close().unwrap();
}

#[test]
fn dump_packet_applies_many_registers() {
    let fake = FakeHandle::new();
    let session = open_fake(fake.clone(), fast_opts()).expect("open fake");
    let dump = encode_register_dump(&[
        (
            ctl_to_reg(Control::ClockSamplerate, Target::Global).unwrap(),
            2,
        ),
        (ctl_to_reg(Control::Reverb, Target::Global).unwrap(), 1),
    ]);
    fake.inject(&dump);
    assert!(wait_until(|| session.snapshot().sample_rate == 48000, 500));
    session.close().unwrap();
}

#[test]
fn refresh_timeout_honors_session_options() {
    let fake = FakeHandle::new();
    fake.set_dump_on_refresh(false);
    fake.set_echo_writes(false);
    let mut opts = fast_opts();
    opts.refresh_timeout = Duration::from_millis(80);
    opts.dump_settle = Duration::from_millis(20);
    opts.reconnect = false;
    let start = Instant::now();
    match open_fake(fake, opts) {
        Err(rme_ucxii::Error::RefreshTimeout) => {}
        Err(e) => panic!("expected RefreshTimeout, got {e}"),
        Ok(_) => panic!("expected RefreshTimeout"),
    }
    assert!(start.elapsed() < Duration::from_millis(800));
}

#[test]
fn fake_close_releases_instance_without_killing_handle() {
    let fake = FakeHandle::new();
    let session = open_fake(fake.clone(), fast_opts()).expect("open fake");
    session.close().unwrap();
    let session = open_fake(fake, fast_opts()).expect("reopen fake after close");
    assert!(session.snapshot().connected);
    session.close().unwrap();
}

#[test]
fn open_waits_for_dump_to_settle() {
    let fake = FakeHandle::new();
    fake.set_register(ctl_to_reg(Control::InputMute, Target::Input(0)).unwrap(), 1);
    fake.set_register(
        ctl_to_reg(Control::ClockSamplerate, Target::Global).unwrap(),
        2,
    );
    let session = open_fake(fake, fast_opts()).expect("open fake");
    let snap = session.snapshot();
    assert_eq!(
        snap.raw(ctl_to_reg(Control::InputMute, Target::Input(0)).unwrap()),
        Some(1)
    );
    assert_eq!(snap.sample_rate, 48000);
    session.close().unwrap();
}

#[test]
fn dynamics_demand_triggers_refresh() {
    let fake = FakeHandle::new();
    let session = open_fake(fake.clone(), fast_opts()).expect("open fake");
    fake.take_outgoing();
    session
        .set_meter_demand(MeterDemand {
            dynamics_meters: true,
            ..MeterDemand::default()
        })
        .unwrap();
    assert!(wait_until(
        || {
            fake.written_registers()
                .iter()
                .any(|(r, v)| *r == REFRESH_REG && *v == 0x67cd)
        },
        400
    ));
    session.close().unwrap();
}

#[test]
fn hardware_open_close_if_free() {
    if std::env::var("RME_UCXII_MIDI").ok().as_deref() != Some("1") {
        return;
    }
    let Ok(devices) = rme_ucxii::list_devices() else {
        return;
    };
    if devices.is_empty() {
        return;
    }
    let id = devices[0].clone();
    let Ok(session) = rme_ucxii::open(id.clone()) else {
        return;
    };
    session.close().unwrap();
    let session = rme_ucxii::open(id).expect("reopen after close");
    assert!(session.snapshot().connected);
    session.close().unwrap();
}

#[test]
fn hardware_optional() {
    if std::env::var("RME_UCXII_MIDI").ok().as_deref() != Some("1") {
        return;
    }
    let devices = rme_ucxii::list_devices().expect("list");
    assert!(!devices.is_empty(), "UCX II MIDI port");
    let session = rme_ucxii::open(devices[0].clone()).expect("open hardware");
    session.refresh().unwrap();
    let snap = session.snapshot();
    assert!(snap.connected);
    let mute_reg = ctl_to_reg(Control::InputMute, Target::Input(0)).unwrap();
    assert!(
        snap.raw(mute_reg).is_some(),
        "refresh dump should include input 1 mute"
    );
    session
        .set_meter_demand(MeterDemand {
            channel_meters: true,
            ..Default::default()
        })
        .unwrap();
    std::thread::sleep(Duration::from_millis(200));
    session.set_meter_demand(MeterDemand::default()).unwrap();
    session.close().unwrap();
}

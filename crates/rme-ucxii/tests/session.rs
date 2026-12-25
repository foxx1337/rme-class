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

use rme_ucxii::map::{ctl_to_reg, Control, Target};
use rme_ucxii::transport::FakeHandle;
use rme_ucxii::{format_snapshot, open_fake, SessionOptions};
use std::time::Duration;

#[test]
fn fake_refresh_dump_formats_typed_snapshot() {
    let fake = FakeHandle::new();
    fake.set_register(
        ctl_to_reg(Control::InputGain, Target::Input(0)).unwrap(),
        120,
    );
    fake.set_register(ctl_to_reg(Control::ClockSource, Target::Global).unwrap(), 0);
    fake.set_register(
        ctl_to_reg(Control::ClockSamplerate, Target::Global).unwrap(),
        2,
    );
    let session = open_fake(
        fake,
        SessionOptions {
            heartbeat_interval: Duration::from_millis(40),
            meter_interval: Duration::from_millis(30),
            refresh_timeout: Duration::from_millis(500),
            dump_settle: Duration::from_millis(30),
            reconnect: true,
            restore: Default::default(),
        },
    )
    .expect("open fake");
    session.wait_for_clock().expect("clock registers");
    let text = format_snapshot(&session.snapshot());
    assert!(text.contains("Mic/Line 1"));
    assert!(text.contains("12.0 dB"));
    assert!(text.contains("48000 Hz"));
    assert!(text.contains("Internal"));
    assert!(text.contains("mix:"));
    session.close().unwrap();
}

#[test]
fn wait_for_clock_times_out_without_clock_registers() {
    let fake = FakeHandle::new();
    fake.set_register(
        ctl_to_reg(Control::InputGain, Target::Input(0)).unwrap(),
        10,
    );
    let session = open_fake(
        fake,
        SessionOptions {
            heartbeat_interval: Duration::from_millis(40),
            meter_interval: Duration::from_millis(30),
            refresh_timeout: Duration::from_millis(80),
            dump_settle: Duration::from_millis(20),
            reconnect: false,
            restore: Default::default(),
        },
    )
    .expect("open fake");
    match session.wait_for_clock() {
        Err(rme_ucxii::Error::RefreshTimeout) => {}
        Err(e) => panic!("expected RefreshTimeout, got {e}"),
        Ok(()) => panic!("expected RefreshTimeout"),
    }
    session.close().unwrap();
}

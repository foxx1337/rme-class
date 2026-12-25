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
            reconnect: true,
            restore: Default::default(),
        },
    )
    .expect("open fake");
    let text = format_snapshot(&session.snapshot());
    assert!(text.contains("Mic/Line 1"));
    assert!(text.contains("12.0 dB"));
    assert!(text.contains("48000 Hz"));
    assert!(text.contains("mix:"));
    session.close().unwrap();
}

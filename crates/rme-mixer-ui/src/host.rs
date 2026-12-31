//! Background UCX II session owner. The UI thread never blocks on MIDI.

use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use rme_ucxii::{
    list_devices, open_with_options, ConnectionState, DeviceId, Event, MeterDemand, Session,
    SessionOptions, UcxiiState, INPUTS, OUTPUTS,
};

use crate::bind::{
    apply_saved_output_mute, apply_saved_playback, apply_write, coalesce_writes, WriteOp,
};
use crate::config::MixerConfig;

/// Channel peak meters for the Input, Playback, and Output rows.
#[derive(Clone, Debug, PartialEq)]
pub struct MeterPeaks {
    pub input: [f32; INPUTS],
    pub playback: [f32; OUTPUTS],
    pub output: [f32; OUTPUTS],
}

impl MeterPeaks {
    pub fn from_snapshot(snap: &UcxiiState) -> Self {
        Self {
            input: snap.input_meters.map(|meter| meter.peak_db),
            playback: snap.playback_meters.map(|meter| meter.peak_db),
            output: snap.output_meters.map(|meter| meter.peak_db),
        }
    }
}

#[derive(Clone, Debug)]
pub enum HostEvent {
    Status(String),
    Snapshot(Box<UcxiiState>),
    Meters(MeterPeaks),
    Devices(Vec<DeviceId>),
    Opened(DeviceId),
}

enum HostCmd {
    Wake,
    Stop,
}

pub struct SessionHost {
    cmd: Sender<HostCmd>,
    events: Receiver<HostEvent>,
    pending_writes: Arc<Mutex<Vec<WriteOp>>>,
    pending_meter: Arc<Mutex<Option<MeterDemand>>>,
    saved_config: Arc<Mutex<MixerConfig>>,
    thread: Option<JoinHandle<()>>,
}

impl SessionHost {
    pub fn start(config: MixerConfig) -> Self {
        let (cmd_tx, cmd_rx) = mpsc::channel();
        let (event_tx, event_rx) = mpsc::channel();
        let pending_writes = Arc::new(Mutex::new(Vec::new()));
        let pending_meter = Arc::new(Mutex::new(None));
        let saved_config = Arc::new(Mutex::new(config));
        let writes = pending_writes.clone();
        let meter = pending_meter.clone();
        let config = saved_config.clone();
        let thread = thread::Builder::new()
            .name("rme-mixer-session".into())
            .spawn(move || run_host(cmd_rx, event_tx, writes, meter, config))
            .expect("session thread");
        Self {
            cmd: cmd_tx,
            events: event_rx,
            pending_writes,
            pending_meter,
            saved_config,
            thread: Some(thread),
        }
    }

    pub fn set_config(&self, config: MixerConfig) {
        *self.saved_config.lock().unwrap() = config;
        let _ = self.cmd.send(HostCmd::Wake);
    }

    pub fn send_writes(&self, writes: Vec<WriteOp>) {
        if writes.is_empty() {
            return;
        }
        coalesce_writes(&mut self.pending_writes.lock().unwrap(), writes);
        let _ = self.cmd.send(HostCmd::Wake);
    }

    pub fn set_meter_demand(&self, demand: MeterDemand) {
        *self.pending_meter.lock().unwrap() = Some(demand);
        let _ = self.cmd.send(HostCmd::Wake);
    }

    pub fn poll(&self) -> Vec<HostEvent> {
        let mut events = Vec::new();
        while let Ok(event) = self.events.try_recv() {
            events.push(event);
        }
        events
    }
}

impl Drop for SessionHost {
    fn drop(&mut self) {
        let _ = self.cmd.send(HostCmd::Stop);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn run_host(
    cmd_rx: Receiver<HostCmd>,
    event_tx: Sender<HostEvent>,
    pending_writes: Arc<Mutex<Vec<WriteOp>>>,
    pending_meter: Arc<Mutex<Option<MeterDemand>>>,
    saved_config: Arc<Mutex<MixerConfig>>,
) {
    let mut session: Option<Session> = None;
    let mut subscription: Option<Receiver<Event>> = None;
    let mut demand = MeterDemand {
        channel_meters: true,
        dynamics_meters: false,
        autolevel_meters: false,
        durec_status: false,
    };
    let mut last_devices: Vec<DeviceId> = Vec::new();
    let mut last_list = std::time::Instant::now()
        .checked_sub(Duration::from_secs(1))
        .unwrap_or_else(std::time::Instant::now);
    let _ = event_tx.send(HostEvent::Status("Looking for Fireface UCX II…".into()));
    loop {
        if last_list.elapsed() >= Duration::from_millis(500) {
            last_devices = unique_devices(list_devices().unwrap_or_default());
            last_list = std::time::Instant::now();
            let _ = event_tx.send(HostEvent::Devices(last_devices.clone()));
        }
        let devices = last_devices.clone();

        if let Some(live) = session.as_ref() {
            let config = saved_config.lock().unwrap().clone();
            if !session_matches_choice(live.device_id(), &config, &devices) {
                if let Some(live) = session.take() {
                    let _ = live.close();
                }
                subscription = None;
            }
        }

        if session.is_none() {
            let config = saved_config.lock().unwrap().clone();
            match connect(&demand, &config, &devices) {
                Ok(opened) => {
                    let id = opened.device_id().clone();
                    subscription = Some(opened.subscribe());
                    if let Err(err) = apply_saved_playback(&opened, &config) {
                        let _ = event_tx.send(HostEvent::Status(format!(
                            "Saved playback write failed: {err}"
                        )));
                    }
                    if let Err(err) = apply_saved_output_mute(&opened, &config) {
                        let _ = event_tx.send(HostEvent::Status(format!(
                            "Saved output mute write failed: {err}"
                        )));
                    }
                    let snap = opened.snapshot();
                    let _ = event_tx.send(HostEvent::Opened(id.clone()));
                    let _ = event_tx.send(HostEvent::Status(format!("Connected  {id}")));
                    let _ = event_tx.send(HostEvent::Snapshot(Box::new(snap)));
                    session = Some(opened);
                }
                Err(message) => {
                    let _ = event_tx.send(HostEvent::Status(message));
                    thread::sleep(Duration::from_millis(500));
                }
            }
        }

        match cmd_rx.recv_timeout(Duration::from_millis(10)) {
            Ok(HostCmd::Stop) => break,
            Ok(HostCmd::Wake) => {}
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        while let Ok(cmd) = cmd_rx.try_recv() {
            if matches!(cmd, HostCmd::Stop) {
                if let Some(session) = session {
                    let _ = session.close();
                }
                return;
            }
        }

        if let Some(next) = pending_meter.lock().unwrap().take() {
            if next != demand {
                demand = next;
                if let Some(session) = &session {
                    let _ = session.set_meter_demand(demand);
                }
            }
        }

        let writes = {
            let mut pending = pending_writes.lock().unwrap();
            std::mem::take(&mut *pending)
        };
        if let Some(session) = &session {
            for write in writes {
                if let Err(err) = apply_write(session, &write) {
                    let _ = event_tx.send(HostEvent::Status(format!("Write failed: {err}")));
                }
            }
        }

        if let (Some(live), Some(rx)) = (&session, &subscription) {
            let mut dirty = false;
            let mut meters_dirty = false;
            while let Ok(event) = rx.try_recv() {
                match event {
                    Event::Connection(ConnectionState::Connected) => {
                        let _ = event_tx.send(HostEvent::Status(format!(
                            "Connected  {}",
                            live.device_id()
                        )));
                        dirty = true;
                    }
                    Event::Connection(ConnectionState::Reconnecting) => {
                        let _ = event_tx.send(HostEvent::Status("Reconnecting…".into()));
                    }
                    Event::Connection(ConnectionState::Disconnected) => {
                        let _ = event_tx.send(HostEvent::Status(
                            "Disconnected. Retrying the same UCX II…".into(),
                        ));
                    }
                    Event::Meters => {
                        meters_dirty = true;
                    }
                    Event::Refreshed
                    | Event::Register { .. }
                    | Event::Mix { .. }
                    | Event::Durec => {
                        dirty = true;
                    }
                    Event::StaleWrite { .. } => {}
                }
            }
            if dirty || meters_dirty {
                let snap = live.snapshot();
                if session_lost(&snap) {
                    // Drop the old model. The next loop opens a new session the
                    // same way process start does, including refresh and routing.
                    session = None;
                    subscription = None;
                    let _ = event_tx.send(HostEvent::Status(
                        "Disconnected. Waiting for Fireface UCX II…".into(),
                    ));
                    continue;
                }
                if dirty {
                    let _ = event_tx.send(HostEvent::Snapshot(Box::new(snap)));
                } else {
                    let _ = event_tx.send(HostEvent::Meters(MeterPeaks::from_snapshot(&snap)));
                }
            } else {
                let snap = live.snapshot();
                if session_lost(&snap) {
                    session = None;
                    subscription = None;
                    let _ = event_tx.send(HostEvent::Status(
                        "Disconnected. Waiting for Fireface UCX II…".into(),
                    ));
                    continue;
                }
            }
        }
    }
    if let Some(session) = session {
        let _ = session.close();
    }
}

fn session_lost(snap: &UcxiiState) -> bool {
    !snap.connected || snap.connection != ConnectionState::Connected
}

fn connect(
    demand: &MeterDemand,
    config: &MixerConfig,
    devices: &[DeviceId],
) -> Result<Session, String> {
    let id = pick_device(devices, config)?;
    // Host owns reconnect: drop this session on loss and open a new one later.
    let mut opts = SessionOptions::default();
    opts.reconnect = false;
    match open_with_options(id, opts) {
        Ok(session) => {
            // DURec status demand re-sends refresh every meter interval. Keep it
            // off until the opening dump and the Room EQ wait have finished.
            let mut opening = *demand;
            opening.durec_status = false;
            let _ = session.set_meter_demand(opening);
            // Room EQ often arrives after the first dump settle. Wait for the
            // read base when the card sends it; a timeout still opens the mixer.
            let _ = session.wait_for_registers(&[rme_ucxii::ROOMEQ_READ_BASE]);
            if demand.durec_status {
                let _ = session.set_meter_demand(*demand);
            }
            Ok(session)
        }
        Err(err) => Err(format!("{err}")),
    }
}

/// Choose the MIDI port to open. A saved identity wins. With no saved port,
/// the first discovered UCX II is used so a single-card setup still connects.
pub fn pick_device(devices: &[DeviceId], config: &MixerConfig) -> Result<DeviceId, String> {
    if config.has_saved_midi() {
        if let Some(found) = devices.iter().find(|id| saved_port_matches(config, id)) {
            return Ok(found.clone());
        }
        let label = config
            .saved_midi_label()
            .unwrap_or_else(|| "saved MIDI port".into());
        return Err(format!("Saved MIDI port {label} is not present"));
    }
    devices
        .first()
        .cloned()
        .ok_or_else(|| "No Fireface UCX II MIDI port found".into())
}

pub fn saved_port_matches(config: &MixerConfig, id: &DeviceId) -> bool {
    if let Some(serial) = config.midi_serial.as_deref().filter(|s| !s.is_empty()) {
        if id.serial.as_deref() == Some(serial) {
            return true;
        }
        if id.serial.is_some() {
            return false;
        }
    }
    if let Some(hw) = config.midi_hw_name.as_deref().filter(|s| !s.is_empty()) {
        if id.hw_name == hw {
            return true;
        }
    }
    config
        .midi_name
        .as_deref()
        .filter(|s| !s.is_empty())
        .is_some_and(|name| id.name == name)
}

fn session_matches_choice(id: &DeviceId, config: &MixerConfig, devices: &[DeviceId]) -> bool {
    if !config.has_saved_midi() {
        return true;
    }
    if saved_port_matches(config, id) {
        return true;
    }
    // Keep the live session if the saved identity is only a stale hw name
    // and discovery still lists this same card.
    devices
        .iter()
        .any(|found| found.hw_name == id.hw_name && saved_port_matches(config, found))
}

pub fn unique_devices(devices: Vec<DeviceId>) -> Vec<DeviceId> {
    let mut out = Vec::new();
    for device in devices {
        if !out
            .iter()
            .any(|seen: &DeviceId| seen.hw_name == device.hw_name)
        {
            out.push(device);
        }
    }
    out
}

pub fn midi_port_label(id: &DeviceId) -> String {
    format!("{}  {}", id.name, id.hw_name)
}

#[cfg(test)]
mod tests {
    use super::{pick_device, saved_port_matches, session_lost, unique_devices, MeterPeaks};
    use crate::config::MixerConfig;
    use rme_ucxii::{ConnectionState, DeviceId, UcxiiState};

    fn port(card: i32, serial: Option<&str>, hw_name: &str) -> DeviceId {
        DeviceId {
            name: format!("Fireface UCX II ({})", serial.unwrap_or("unknown")),
            serial: serial.map(str::to_string),
            card,
            device: 0,
            subdevice: 1,
            hw_name: hw_name.into(),
        }
    }

    #[test]
    fn meter_peaks_copy_channel_peaks_only() {
        let mut snap = UcxiiState::new();
        snap.input_meters[2].peak_db = -12.0;
        snap.playback_meters[0].peak_db = -6.0;
        snap.output_meters[6].peak_db = -3.0;
        let peaks = MeterPeaks::from_snapshot(&snap);
        assert_eq!(peaks.input[2], -12.0);
        assert_eq!(peaks.playback[0], -6.0);
        assert_eq!(peaks.output[6], -3.0);
    }

    #[test]
    fn lost_session_is_dropped_for_a_fresh_open() {
        let mut snap = UcxiiState::new();
        snap.connected = true;
        snap.connection = ConnectionState::Connected;
        assert!(!session_lost(&snap));

        snap.connected = false;
        snap.connection = ConnectionState::Disconnected;
        assert!(session_lost(&snap));

        snap.connection = ConnectionState::Reconnecting;
        assert!(session_lost(&snap));
    }

    #[test]
    fn unsaved_choice_opens_the_first_port() {
        let devices = vec![
            port(3, Some("24215988"), "hw:3,0,1"),
            port(4, Some("111"), "hw:4,0,1"),
        ];
        let picked = pick_device(&devices, &MixerConfig::default()).unwrap();
        assert_eq!(picked.hw_name, "hw:3,0,1");
    }

    #[test]
    fn saved_serial_wins_after_card_index_change() {
        let mut config = MixerConfig::default();
        config.remember_midi_port(Some("24215988"), "Fireface UCX II (24215988)", "hw:3,0,1");
        let moved = port(5, Some("24215988"), "hw:5,0,1");
        assert!(saved_port_matches(&config, &moved));
        let picked = pick_device(&[moved.clone()], &config).unwrap();
        assert_eq!(picked, moved);
    }

    #[test]
    fn missing_saved_port_does_not_open_another_card() {
        let mut config = MixerConfig::default();
        config.remember_midi_port(Some("24215988"), "Fireface UCX II (24215988)", "hw:3,0,1");
        let other = port(4, Some("999"), "hw:4,0,1");
        let err = pick_device(&[other], &config).unwrap_err();
        assert!(err.contains("is not present"));
        assert!(err.contains("Fireface UCX II (24215988)"));
    }

    #[test]
    fn duplicate_capture_playback_lines_collapse() {
        let a = port(3, Some("24215988"), "hw:3,0,1");
        let unique = unique_devices(vec![a.clone(), a.clone()]);
        assert_eq!(unique, vec![a]);
    }
}

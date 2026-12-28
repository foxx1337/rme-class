//! Background UCX II session owner. The UI thread never blocks on MIDI.

use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use rme_ucxii::{
    list_devices, open_with_options, ConnectionState, Event, MeterDemand, Session, SessionOptions,
    UcxiiState,
};

use crate::bind::{
    apply_saved_output_mute, apply_saved_playback, apply_write, coalesce_writes, WriteOp,
};
use crate::config::MixerConfig;

#[derive(Clone, Debug)]
pub enum HostEvent {
    Status(String),
    Snapshot(Box<UcxiiState>),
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
    let _ = event_tx.send(HostEvent::Status("Looking for Fireface UCX II…".into()));
    loop {
        if session.is_none() {
            match connect(&demand) {
                Ok(opened) => {
                    let name = opened.device_id().to_string();
                    subscription = Some(opened.subscribe());
                    let config = saved_config.lock().unwrap().clone();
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
                    let _ = event_tx.send(HostEvent::Status(format!("Connected  {name}")));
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
                    Event::Meters
                    | Event::Refreshed
                    | Event::Register { .. }
                    | Event::Mix { .. } => {
                        dirty = true;
                    }
                    Event::StaleWrite { .. } | Event::Durec => {}
                }
            }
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
            if dirty || snap.meter_demand.channel_meters {
                let _ = event_tx.send(HostEvent::Snapshot(Box::new(snap)));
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

fn connect(demand: &MeterDemand) -> Result<Session, String> {
    let devices = list_devices().map_err(|err| format!("MIDI list failed: {err}"))?;
    let Some(id) = devices.into_iter().next() else {
        return Err("No Fireface UCX II MIDI port found".into());
    };
    // Host owns reconnect: drop this session on loss and open a new one later.
    let mut opts = SessionOptions::default();
    opts.reconnect = false;
    match open_with_options(id, opts) {
        Ok(session) => {
            let _ = session.set_meter_demand(*demand);
            Ok(session)
        }
        Err(err) => Err(format!("{err}")),
    }
}

#[cfg(test)]
mod tests {
    use super::session_lost;
    use rme_ucxii::{ConnectionState, UcxiiState};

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
}

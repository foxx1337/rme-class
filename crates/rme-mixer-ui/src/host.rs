//! Background UCX II session owner. The UI thread never blocks on MIDI.

use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use rme_ucxii::{list_devices, open, ConnectionState, Event, MeterDemand, Session, UcxiiState};

use crate::bind::{apply_write, WriteOp};

#[derive(Clone, Debug)]
pub enum HostEvent {
    Status(String),
    Snapshot(Box<UcxiiState>),
}

enum HostCmd {
    Writes(Vec<WriteOp>),
    Meter(MeterDemand),
    Stop,
}

pub struct SessionHost {
    cmd: Sender<HostCmd>,
    events: Receiver<HostEvent>,
    thread: Option<JoinHandle<()>>,
}

impl SessionHost {
    pub fn start() -> Self {
        let (cmd_tx, cmd_rx) = mpsc::channel();
        let (event_tx, event_rx) = mpsc::channel();
        let thread = thread::Builder::new()
            .name("rme-mixer-session".into())
            .spawn(move || run_host(cmd_rx, event_tx))
            .expect("session thread");
        Self {
            cmd: cmd_tx,
            events: event_rx,
            thread: Some(thread),
        }
    }

    pub fn send_writes(&self, writes: Vec<WriteOp>) {
        if !writes.is_empty() {
            let _ = self.cmd.send(HostCmd::Writes(writes));
        }
    }

    pub fn set_meter_demand(&self, demand: MeterDemand) {
        let _ = self.cmd.send(HostCmd::Meter(demand));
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

fn run_host(cmd_rx: Receiver<HostCmd>, event_tx: Sender<HostEvent>) {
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

        match cmd_rx.recv_timeout(Duration::from_millis(30)) {
            Ok(HostCmd::Stop) => break,
            Ok(HostCmd::Meter(next)) => {
                demand = next;
                if let Some(session) = &session {
                    let _ = session.set_meter_demand(demand);
                }
            }
            Ok(HostCmd::Writes(writes)) => {
                if let Some(session) = &session {
                    for write in writes {
                        if let Err(err) = apply_write(session, &write) {
                            let _ =
                                event_tx.send(HostEvent::Status(format!("Write failed: {err}")));
                        }
                    }
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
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
            if snap.connection == ConnectionState::Disconnected && !snap.connected {
                session = None;
                subscription = None;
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

fn connect(demand: &MeterDemand) -> Result<Session, String> {
    let devices = list_devices().map_err(|err| format!("MIDI list failed: {err}"))?;
    let Some(id) = devices.into_iter().next() else {
        return Err("No Fireface UCX II MIDI port found".into());
    };
    match open(id) {
        Ok(session) => {
            let _ = session.set_meter_demand(*demand);
            Ok(session)
        }
        Err(err) => Err(format!("{err}")),
    }
}

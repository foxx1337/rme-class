//! Session: open, refresh, snapshot, subscribe, set, mix, meter demand, reconnect.

use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::alsa_midi;
use crate::convert::{clamp_pan, encode_ui_value, Value};
use crate::error::{Error, Result};
use crate::map::{
    ctl_to_reg, mix_level_reg, mix_reg, playback_fx_reg, roomeq_read_reg, roomeq_write_reg,
    Control, Target, HEARTBEAT_REG, INPUTS, OUTPUTS, REFRESH_REG, REFRESH_VALUE, SOURCES,
};
use crate::mix::{db_to_linear, hardware_mix_gain, pack_mix_level, set_level, Level, MixSend};
use crate::state::{
    pack_name, ConnectionState, DurecCommand, Event, MeterDemand, MixSource, RestoreHint,
    UcxiiState,
};
use crate::sysex::{
    decode_register_word, decode_rme_packet, encode_meter_request, encode_register_packet,
    encode_u32_payload, SysExAssembler,
};
use crate::transport::{DeviceId, FakeDevice, FakeHandle, MidiTransport};

/// Timing knobs. Tests can shorten intervals.
#[derive(Clone, Debug)]
pub struct SessionOptions {
    pub heartbeat_interval: Duration,
    pub meter_interval: Duration,
    pub refresh_timeout: Duration,
    pub dump_settle: Duration,
    pub reconnect: bool,
    pub restore: RestoreHint,
}

impl Default for SessionOptions {
    fn default() -> Self {
        Self {
            heartbeat_interval: Duration::from_millis(100),
            meter_interval: Duration::from_millis(80),
            refresh_timeout: Duration::from_secs(5),
            dump_settle: Duration::from_millis(150),
            reconnect: true,
            restore: RestoreHint::default(),
        }
    }
}

enum Cmd {
    Refresh,
    Set {
        ctl: Control,
        target: Target,
        value: Value,
        reply: Sender<Result<()>>,
    },
    SetMix {
        output: u8,
        source: MixSource,
        send: MixSend,
        reply: Sender<Result<()>>,
    },
    SetStereo {
        output_bus: bool,
        pair: u8,
        stereo: bool,
        reply: Sender<Result<()>>,
    },
    SetName {
        target: Target,
        name: String,
        reply: Sender<Result<()>>,
    },
    MeterDemand {
        demand: MeterDemand,
        reply: Sender<Result<()>>,
    },
    Durec {
        cmd: DurecCommand,
        reply: Sender<Result<()>>,
    },
    Loopback {
        output: u8,
        on: bool,
        reply: Sender<Result<()>>,
    },
    EqdRecord {
        on: bool,
        reply: Sender<Result<()>>,
    },
    Close,
}

struct Shared {
    state: Mutex<UcxiiState>,
    subscribers: Mutex<Vec<Sender<Event>>>,
    restore: RestoreHint,
    restore_after_refresh: Mutex<bool>,
}

/// Live UCX II session. Hardware writes happen on set/mix/refresh/durec/loopback.
/// `snapshot` and `subscribe` only read the model.
pub struct Session {
    shared: Arc<Shared>,
    cmd: Sender<Cmd>,
    thread: Option<JoinHandle<()>>,
    id: DeviceId,
    refresh_timeout: Duration,
    dump_settle: Duration,
}

/// Open a discovered device.
pub fn open(id: DeviceId) -> Result<Session> {
    open_with_options(id, SessionOptions::default())
}

/// Open with explicit options.
pub fn open_with_options(id: DeviceId, opts: SessionOptions) -> Result<Session> {
    let transport = alsa_midi::open_device(&id)?;
    Session::start(Box::new(transport), id, opts, None)
}

/// Open using a caller-supplied transport (tests, fake device).
pub fn open_with(
    transport: Box<dyn MidiTransport>,
    opts: SessionOptions,
    fake: Option<FakeHandle>,
) -> Result<Session> {
    let id = transport.identity().clone();
    Session::start(transport, id, opts, fake)
}

impl Session {
    fn start(
        transport: Box<dyn MidiTransport>,
        id: DeviceId,
        opts: SessionOptions,
        fake: Option<FakeHandle>,
    ) -> Result<Session> {
        let restore = opts.restore.clone();
        let refresh_timeout = opts.refresh_timeout;
        let dump_settle = opts.dump_settle;
        let shared = Arc::new(Shared {
            state: Mutex::new(UcxiiState::new()),
            subscribers: Mutex::new(Vec::new()),
            restore: restore.clone(),
            restore_after_refresh: Mutex::new(false),
        });
        {
            let mut st = shared.state.lock().unwrap();
            st.connected = true;
            st.connection = ConnectionState::Connected;
            st.apply_restore(&restore);
        }
        let (tx, rx) = mpsc::channel();
        let shared_t = shared.clone();
        let id_t = id.clone();
        let thread = thread::Builder::new()
            .name("rme-ucxii".into())
            .spawn(move || io_loop(transport, shared_t, rx, opts, id_t, fake))
            .map_err(|e| Error::OpenFailed {
                path: id.hw_name.clone(),
                reason: e.to_string(),
            })?;

        let session = Session {
            shared,
            cmd: tx,
            thread: Some(thread),
            id,
            refresh_timeout,
            dump_settle,
        };
        session.refresh()?;
        session.wait_refresh()?;
        Ok(session)
    }

    fn wait_refresh(&self) -> Result<()> {
        let deadline = Instant::now() + self.refresh_timeout;
        let mut last_len = 0usize;
        let mut stable_since: Option<Instant> = None;
        while Instant::now() < deadline {
            let st = self.shared.state.lock().unwrap();
            if !st.connected {
                return Err(Error::Disconnected);
            }
            let len = st.registers.len();
            drop(st);
            if len > 0 {
                if len != last_len {
                    last_len = len;
                    stable_since = Some(Instant::now());
                } else if stable_since
                    .map(|t| t.elapsed() >= self.dump_settle)
                    .unwrap_or(false)
                {
                    return Ok(());
                }
            }
            thread::sleep(Duration::from_millis(5));
        }
        let st = self.shared.state.lock().unwrap();
        if !st.registers.is_empty()
            && stable_since
                .map(|t| t.elapsed() >= self.dump_settle)
                .unwrap_or(false)
        {
            Ok(())
        } else {
            Err(Error::RefreshTimeout)
        }
    }

    /// Device identity.
    pub fn device_id(&self) -> &DeviceId {
        &self.id
    }

    /// Write refresh register `0x3E04 = 0x67CD`. Hardware write.
    pub fn refresh(&self) -> Result<()> {
        self.cmd.send(Cmd::Refresh).map_err(|_| Error::Disconnected)
    }

    /// Wait until every listed register is present, or `refresh_timeout` elapses.
    pub fn wait_for_registers(&self, regs: &[u16]) -> Result<()> {
        let deadline = Instant::now() + self.refresh_timeout;
        while Instant::now() < deadline {
            let st = self.shared.state.lock().unwrap();
            if !st.connected {
                return Err(Error::Disconnected);
            }
            if regs.iter().all(|reg| st.raw(*reg).is_some()) {
                return Ok(());
            }
            drop(st);
            thread::sleep(Duration::from_millis(5));
        }
        let st = self.shared.state.lock().unwrap();
        if regs.iter().all(|reg| st.raw(*reg).is_some()) {
            Ok(())
        } else {
            Err(Error::RefreshTimeout)
        }
    }

    /// Wait until clock source `0x3064` and sample rate `0x3065` are in the dump.
    pub fn wait_for_clock(&self) -> Result<()> {
        self.wait_for_registers(&[
            crate::map::CLOCK_SOURCE_REG,
            crate::map::CLOCK_SAMPLERATE_REG,
        ])
    }

    /// Read the in-memory model. Does not touch hardware.
    pub fn snapshot(&self) -> UcxiiState {
        self.shared.state.lock().unwrap().clone()
    }

    /// Subscribe to model events. Does not touch hardware.
    pub fn subscribe(&self) -> Receiver<Event> {
        let (tx, rx) = mpsc::channel();
        self.shared.subscribers.lock().unwrap().push(tx);
        rx
    }

    /// Write a control. The local snapshot is updated first, then the card.
    /// A later register echo still confirms it.
    pub fn set(&self, ctl: Control, target: Target, value: Value) -> Result<()> {
        let (tx, rx) = mpsc::channel();
        self.cmd
            .send(Cmd::Set {
                ctl,
                target,
                value,
                reply: tx,
            })
            .map_err(|_| Error::Disconnected)?;
        rx.recv().map_err(|_| Error::Disconnected)?
    }

    /// Update a mix send. Hardware write of MIX_LEVEL and MIX dB/pan.
    pub fn set_mix(&self, output: u8, source: MixSource, send: MixSend) -> Result<()> {
        let (tx, rx) = mpsc::channel();
        self.cmd
            .send(Cmd::SetMix {
                output,
                source,
                send,
                reply: tx,
            })
            .map_err(|_| Error::Disconnected)?;
        rx.recv().map_err(|_| Error::Disconnected)?
    }

    /// Set stereo on a pair. Hardware write of both channels.
    pub fn set_stereo(&self, output_bus: bool, pair: u8, stereo: bool) -> Result<()> {
        let (tx, rx) = mpsc::channel();
        self.cmd
            .send(Cmd::SetStereo {
                output_bus,
                pair,
                stereo,
                reply: tx,
            })
            .map_err(|_| Error::Disconnected)?;
        rx.recv().map_err(|_| Error::Disconnected)?
    }

    /// Current restore hint. Local-only fields are reapplied after every refresh.
    pub fn restore_hint(&self) -> RestoreHint {
        self.shared.restore.clone()
    }

    /// Write a 12-byte channel name. Hardware write.
    pub fn set_name(&self, target: Target, name: &str) -> Result<()> {
        let (tx, rx) = mpsc::channel();
        self.cmd
            .send(Cmd::SetName {
                target,
                name: name.to_string(),
                reply: tx,
            })
            .map_err(|_| Error::Disconnected)?;
        rx.recv().map_err(|_| Error::Disconnected)?
    }

    /// Enable or disable meter polling. Does not itself read channel registers.
    pub fn set_meter_demand(&self, demand: MeterDemand) -> Result<()> {
        let (tx, rx) = mpsc::channel();
        self.cmd
            .send(Cmd::MeterDemand { demand, reply: tx })
            .map_err(|_| Error::Disconnected)?;
        rx.recv().map_err(|_| Error::Disconnected)?
    }

    /// DURec transport. Hardware write.
    pub fn durec(&self, cmd: DurecCommand) -> Result<()> {
        let (tx, rx) = mpsc::channel();
        self.cmd
            .send(Cmd::Durec { cmd, reply: tx })
            .map_err(|_| Error::Disconnected)?;
        rx.recv().map_err(|_| Error::Disconnected)?
    }

    /// Output loopback via SysEx sub-id 3. Hardware write.
    pub fn loopback(&self, output: u8, on: bool) -> Result<()> {
        let (tx, rx) = mpsc::channel();
        self.cmd
            .send(Cmd::Loopback {
                output,
                on,
                reply: tx,
            })
            .map_err(|_| Error::Disconnected)?;
        rx.recv().map_err(|_| Error::Disconnected)?
    }

    /// EQ/dynamics record flag via SysEx sub-id 4. Hardware write.
    pub fn eqd_record(&self, on: bool) -> Result<()> {
        let (tx, rx) = mpsc::channel();
        self.cmd
            .send(Cmd::EqdRecord { on, reply: tx })
            .map_err(|_| Error::Disconnected)?;
        rx.recv().map_err(|_| Error::Disconnected)?
    }

    /// Stop the I/O thread and close the port.
    pub fn close(mut self) -> Result<()> {
        let _ = self.cmd.send(Cmd::Close);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        Ok(())
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.cmd.send(Cmd::Close);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn emit(shared: &Shared, event: Event) {
    let mut subs = shared.subscribers.lock().unwrap();
    subs.retain(|tx| tx.send(event.clone()).is_ok());
}

fn write_reg(t: &mut dyn MidiTransport, reg: u16, val: u16) -> Result<()> {
    t.write_midi(&encode_register_packet(reg, val))
}

fn io_loop(
    mut transport: Box<dyn MidiTransport>,
    shared: Arc<Shared>,
    rx: Receiver<Cmd>,
    opts: SessionOptions,
    id: DeviceId,
    fake: Option<FakeHandle>,
) {
    let mut assembler = SysExAssembler::new();
    let mut serial: u16 = 0;
    let mut last_hb = Instant::now() - opts.heartbeat_interval;
    let mut last_meter = Instant::now() - opts.meter_interval;
    let mut last_block_poll = Instant::now() - opts.meter_interval;
    let mut demand = MeterDemand::default();
    let mut buf = [0u8; 1024];
    let mut pending_writes: Vec<(u16, i16, Instant)> = Vec::new();

    loop {
        match rx.recv_timeout(Duration::from_millis(10)) {
            Ok(Cmd::Close) => {
                transport.close();
                break;
            }
            Ok(cmd) => {
                if let Err(e) = handle_cmd(
                    &mut *transport,
                    &shared,
                    cmd,
                    &mut demand,
                    &mut pending_writes,
                ) {
                    if matches!(e, Error::Disconnected | Error::Io { .. }) {
                        handle_disconnect(
                            &mut transport,
                            &shared,
                            &opts,
                            &id,
                            fake.as_ref(),
                            &mut assembler,
                        );
                    }
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }

        if !transport.is_connected() {
            handle_disconnect(
                &mut transport,
                &shared,
                &opts,
                &id,
                fake.as_ref(),
                &mut assembler,
            );
            demand = shared.state.lock().unwrap().meter_demand;
            continue;
        }

        match transport.read_midi(&mut buf, Duration::from_millis(5)) {
            Ok(n) if n > 0 => {
                for frame in assembler.push(&buf[..n]) {
                    handle_frame(&shared, &frame, &mut pending_writes);
                }
            }
            Ok(_) => {}
            Err(_) => {
                handle_disconnect(
                    &mut transport,
                    &shared,
                    &opts,
                    &id,
                    fake.as_ref(),
                    &mut assembler,
                );
                continue;
            }
        }

        let now = Instant::now();
        if now.duration_since(last_hb) >= opts.heartbeat_interval {
            if write_reg(&mut *transport, HEARTBEAT_REG, serial).is_err() {
                handle_disconnect(
                    &mut transport,
                    &shared,
                    &opts,
                    &id,
                    fake.as_ref(),
                    &mut assembler,
                );
                continue;
            }
            serial = (serial + 1) & 0xf;
            last_hb = now;
        }
        if demand.channel_meters && now.duration_since(last_meter) >= opts.meter_interval {
            if transport.write_midi(&encode_meter_request()).is_err() {
                handle_disconnect(
                    &mut transport,
                    &shared,
                    &opts,
                    &id,
                    fake.as_ref(),
                    &mut assembler,
                );
                continue;
            }
            last_meter = now;
        }
        if (demand.dynamics_meters || demand.autolevel_meters || demand.durec_status)
            && now.duration_since(last_block_poll) >= opts.meter_interval
        {
            *shared.restore_after_refresh.lock().unwrap() = true;
            if write_reg(&mut *transport, REFRESH_REG, REFRESH_VALUE).is_err() {
                handle_disconnect(
                    &mut transport,
                    &shared,
                    &opts,
                    &id,
                    fake.as_ref(),
                    &mut assembler,
                );
                continue;
            }
            last_block_poll = now;
        }

        pending_writes.retain(|(reg, _, at)| {
            if now.duration_since(*at) > Duration::from_millis(500) {
                let seen = shared.state.lock().unwrap().raw(*reg).is_some();
                if !seen {
                    emit(&shared, Event::StaleWrite { reg: *reg });
                }
                false
            } else {
                true
            }
        });
    }
}

fn handle_disconnect(
    transport: &mut Box<dyn MidiTransport>,
    shared: &Shared,
    opts: &SessionOptions,
    id: &DeviceId,
    fake: Option<&FakeHandle>,
    assembler: &mut SysExAssembler,
) {
    {
        let mut st = shared.state.lock().unwrap();
        if st.connection != ConnectionState::Disconnected {
            st.connected = false;
            st.connection = ConnectionState::Disconnected;
            emit(shared, Event::Connection(ConnectionState::Disconnected));
        }
    }
    transport.close();
    if !opts.reconnect {
        thread::sleep(Duration::from_millis(50));
        return;
    }
    {
        let mut st = shared.state.lock().unwrap();
        st.connection = ConnectionState::Reconnecting;
        emit(shared, Event::Connection(ConnectionState::Reconnecting));
    }
    let mut delay = Duration::from_millis(50);
    for _ in 0..8 {
        thread::sleep(delay);
        delay = (delay * 2).min(Duration::from_millis(800));
        let reopened: Result<Box<dyn MidiTransport>> = if let Some(h) = fake {
            if h_connected(h) {
                Ok(Box::new(FakeDevice::new(h.clone())))
            } else {
                Err(Error::Disconnected)
            }
        } else {
            alsa_midi::reopen(id).map(|t| Box::new(t) as Box<dyn MidiTransport>)
        };
        if let Ok(t) = reopened {
            *transport = t;
            *assembler = SysExAssembler::new();
            *shared.restore_after_refresh.lock().unwrap() = true;
            let _ = write_reg(&mut **transport, REFRESH_REG, REFRESH_VALUE);
            let demand = shared.state.lock().unwrap().meter_demand;
            if demand.channel_meters {
                let _ = transport.write_midi(&encode_meter_request());
            }
            if demand.dynamics_meters || demand.autolevel_meters || demand.durec_status {
                *shared.restore_after_refresh.lock().unwrap() = true;
                let _ = write_reg(&mut **transport, REFRESH_REG, REFRESH_VALUE);
            }
            let mut st = shared.state.lock().unwrap();
            st.connected = true;
            st.connection = ConnectionState::Connected;
            st.meter_demand = demand;
            emit(shared, Event::Connection(ConnectionState::Connected));
            return;
        }
    }
}

fn h_connected(h: &FakeHandle) -> bool {
    // FakeHandle reconnect() sets connected; FakeDevice reads that flag.
    // After disconnect, tests call reconnect() then the loop reopens.
    struct Probe(FakeHandle);
    impl Probe {
        fn connected(&self) -> bool {
            FakeDevice::new(self.0.clone()).is_connected()
        }
    }
    Probe(h.clone()).connected()
}

fn handle_cmd(
    transport: &mut dyn MidiTransport,
    shared: &Shared,
    cmd: Cmd,
    demand: &mut MeterDemand,
    pending: &mut Vec<(u16, i16, Instant)>,
) -> Result<()> {
    if !transport.is_connected() {
        match cmd {
            Cmd::Set { reply, .. }
            | Cmd::SetMix { reply, .. }
            | Cmd::SetStereo { reply, .. }
            | Cmd::SetName { reply, .. }
            | Cmd::MeterDemand { reply, .. }
            | Cmd::Durec { reply, .. }
            | Cmd::Loopback { reply, .. }
            | Cmd::EqdRecord { reply, .. } => {
                let _ = reply.send(Err(Error::Disconnected));
            }
            Cmd::Refresh | Cmd::Close => {}
        }
        return Err(Error::Disconnected);
    }
    match cmd {
        Cmd::Refresh => {
            {
                let mut st = shared.state.lock().unwrap();
                st.dsp_vers = -1;
                st.dsp_load = -1;
            }
            *shared.restore_after_refresh.lock().unwrap() = true;
            write_reg(transport, REFRESH_REG, REFRESH_VALUE)?;
        }
        Cmd::Set {
            ctl,
            target,
            value,
            reply,
        } => {
            let r = do_set(transport, shared, ctl, target, &value, pending);
            let _ = reply.send(r.as_ref().map(|_| ()).map_err(|e| clone_err(e)));
            r?;
        }
        Cmd::SetMix {
            output,
            source,
            send,
            reply,
        } => {
            let r = do_set_mix(transport, shared, output, source, send, pending);
            let _ = reply.send(r.as_ref().map(|_| ()).map_err(|e| clone_err(e)));
            r?;
        }
        Cmd::SetStereo {
            output_bus,
            pair,
            stereo,
            reply,
        } => {
            let r = do_set_stereo(transport, shared, output_bus, pair, stereo, pending);
            let _ = reply.send(r.as_ref().map(|_| ()).map_err(|e| clone_err(e)));
            r?;
        }
        Cmd::SetName {
            target,
            name,
            reply,
        } => {
            let r = do_set_name(transport, shared, target, &name, pending);
            let _ = reply.send(r.as_ref().map(|_| ()).map_err(|e| clone_err(e)));
            r?;
        }
        Cmd::MeterDemand { demand: d, reply } => {
            let need_refresh = (d.dynamics_meters && !demand.dynamics_meters)
                || (d.autolevel_meters && !demand.autolevel_meters)
                || (d.durec_status && !demand.durec_status);
            *demand = d;
            shared.state.lock().unwrap().meter_demand = d;
            if need_refresh {
                *shared.restore_after_refresh.lock().unwrap() = true;
                if let Err(e) = write_reg(transport, REFRESH_REG, REFRESH_VALUE) {
                    let _ = reply.send(Err(clone_err(&e)));
                    return Err(e);
                }
            }
            let _ = reply.send(Ok(()));
        }
        Cmd::Durec { cmd, reply } => {
            let r = do_durec(transport, cmd, pending);
            let _ = reply.send(r.as_ref().map(|_| ()).map_err(|e| clone_err(e)));
            r?;
        }
        Cmd::Loopback { output, on, reply } => {
            let val = ((on as u32) << 7) | (output as u32);
            let r = transport.write_midi(&encode_u32_payload(3, val));
            let _ = reply.send(r.as_ref().map(|_| ()).map_err(|e| clone_err(e)));
            r?;
        }
        Cmd::EqdRecord { on, reply } => {
            let r = transport.write_midi(&encode_u32_payload(4, on as u32));
            let _ = reply.send(r.as_ref().map(|_| ()).map_err(|e| clone_err(e)));
            r?;
        }
        Cmd::Close => {}
    }
    Ok(())
}

fn clone_err(e: &Error) -> Error {
    match e {
        Error::NoMatchingPort => Error::NoMatchingPort,
        Error::OpenFailed { path, reason } => Error::OpenFailed {
            path: path.clone(),
            reason: reason.clone(),
        },
        Error::Io { path, source } => Error::Io {
            path: path.clone(),
            source: std::io::Error::new(source.kind(), source.to_string()),
        },
        Error::Disconnected => Error::Disconnected,
        Error::BadSysex => Error::BadSysex,
        Error::BadParity { word } => Error::BadParity { word: *word },
        Error::UnknownSubId(id) => Error::UnknownSubId(*id),
        Error::RefreshTimeout => Error::RefreshTimeout,
        Error::InvalidControl => Error::InvalidControl,
        Error::FlagGate => Error::FlagGate,
        Error::InvalidValue => Error::InvalidValue,
        Error::InvalidIndex => Error::InvalidIndex,
    }
}

fn do_set(
    transport: &mut dyn MidiTransport,
    shared: &Shared,
    ctl: Control,
    target: Target,
    value: &Value,
    pending: &mut Vec<(u16, i16, Instant)>,
) -> Result<()> {
    if ctl == Control::InputMute {
        let mute = value.as_bool()?;
        let src = match target {
            Target::Input(i) => i as usize,
            Target::Playback(i) if (i as usize) < OUTPUTS => INPUTS + i as usize,
            _ => return Err(Error::InvalidControl),
        };
        if let Target::Input(_) = target {
            let raw = encode_ui_value(ctl, target, value)?;
            let reg = ctl_to_reg(ctl, target)?;
            store_local_register(shared, reg, raw);
            write_reg(transport, reg, raw)?;
            note_pending(pending, reg, raw);
        }
        let mix_writes = mute_input_matrix_local(shared, src, mute)?;
        write_mute_matrix(transport, pending, mix_writes)?;
        if src >= INPUTS {
            write_playback_fx_for_source(transport, shared, pending, src)?;
        }
        return Ok(());
    }
    if matches!(
        (ctl, target),
        (
            Control::InputFxSend | Control::InputPhase | Control::InputMsProc,
            Target::Playback(_)
        )
    ) {
        return do_set_playback_channel(transport, shared, ctl, target, value, pending);
    }
    if ctl == Control::InputStereo {
        if let Target::Playback(i) = target {
            return do_set_playback_stereo(shared, i & !1, value.as_bool()?);
        }
        return do_set_stereo(
            transport,
            shared,
            false,
            match target {
                Target::Input(i) => i & !1,
                _ => return Err(Error::InvalidControl),
            },
            value.as_bool()?,
            pending,
        );
    }
    let raw = encode_ui_value(ctl, target, value)?;
    let reg = ctl_to_reg(ctl, target)?;
    // Mix writes already update the local matrix in do_set_mix. Every other
    // control write stores the register first so a stale meter snapshot or
    // card read cannot restore the previous value. The card write follows.
    store_local_register(shared, reg, raw);
    write_reg(transport, reg, raw)?;
    note_pending(pending, reg, raw);
    // Some UCX II firmware ignores Room EQ writes at 0x3400 and only keeps
    // the same value written at the dump address 0x35D0.
    if let Some(read) = roomeq_read_reg(reg) {
        write_reg(transport, read, raw)?;
    }
    Ok(())
}

fn store_local_register(shared: &Shared, reg: u16, raw: u16) {
    let mut st = shared.state.lock().unwrap();
    store_register_pair(&mut st, reg, raw as i16);
    st.rebuild_ui();
}

fn store_register_pair(st: &mut UcxiiState, reg: u16, val: i16) {
    st.registers.insert(reg, val);
    // Room EQ writes 0x3400 and dumps 0x35D0. Keep both so a later snapshot
    // that prefers the dump register still shows the value just written.
    if let Some(read) = roomeq_read_reg(reg) {
        st.registers.insert(read, val);
    } else if let Some(write) = roomeq_write_reg(reg) {
        st.registers.insert(write, val);
    }
}

fn pending_reg(reg: u16) -> u16 {
    roomeq_write_reg(reg).unwrap_or(reg)
}

fn mute_input_matrix_local(
    shared: &Shared,
    mut src: usize,
    mute: bool,
) -> Result<Vec<(u8, u8, f32)>> {
    let mut st = shared.state.lock().unwrap();
    if src >= SOURCES {
        return Err(Error::InvalidIndex);
    }
    if st.sources.stereo[src] && src & 1 == 1 {
        src -= 1;
    }
    if st.sources.mute[src] == mute {
        st.rebuild_ui();
        return Ok(Vec::new());
    }
    st.sources.mute[src] = mute;
    let stereo = st.sources.stereo[src];
    if stereo && src + 1 < SOURCES {
        st.sources.mute[src + 1] = mute;
    }
    let mut writes = Vec::new();
    for out in 0..OUTPUTS {
        let g0 = st.mix.cells[out][src];
        if g0.abs() > 0.0 {
            let gain = if mute {
                0.0
            } else {
                hardware_mix_gain(&st.mix, &st.sources, out, src)
            };
            writes.push((out as u8, src as u8, gain));
        }
        if stereo && src + 1 < SOURCES {
            let g1 = st.mix.cells[out][src + 1];
            if g1.abs() > 0.0 {
                let gain = if mute {
                    0.0
                } else {
                    hardware_mix_gain(&st.mix, &st.sources, out, src + 1)
                };
                writes.push((out as u8, (src + 1) as u8, gain));
            }
        }
    }
    st.rebuild_ui();
    Ok(writes)
}

fn write_mute_matrix(
    transport: &mut dyn MidiTransport,
    pending: &mut Vec<(u16, i16, Instant)>,
    writes: Vec<(u8, u8, f32)>,
) -> Result<()> {
    for (out, s, level) in writes {
        let reg = mix_level_reg(out, s)?;
        let raw = pack_mix_level(level);
        write_reg(transport, reg, raw)?;
        note_pending(pending, reg, raw);
    }
    Ok(())
}

fn do_set_mix(
    transport: &mut dyn MidiTransport,
    shared: &Shared,
    output: u8,
    source: MixSource,
    mut send: MixSend,
    pending: &mut Vec<(u16, i16, Instant)>,
) -> Result<()> {
    if output as usize >= OUTPUTS {
        return Err(Error::InvalidIndex);
    }
    let src = source.index();
    if src >= SOURCES {
        return Err(Error::InvalidIndex);
    }
    send.pan = clamp_pan(send.pan as i32);
    send.width = send.width.clamp(-100, 100);

    let (level_writes, db_pan) = {
        let mut st = shared.state.lock().unwrap();
        let mut out = output as usize;
        let mut in_src = src;
        if st.mix.output_stereo[out] && out & 1 == 1 {
            out -= 1;
        }
        if st.sources.stereo[in_src] && in_src & 1 == 1 {
            in_src -= 1;
        }
        st.sources.width[in_src] = send.width;
        if in_src + 1 < SOURCES {
            st.sources.width[in_src + 1] = send.width;
        }
        let level = Level {
            vol: db_to_linear(send.db),
            pan: send.pan,
            width: send.width,
        };
        let flags = st.sources.clone();
        let w = set_level(&mut st.mix, &flags, out, in_src, true, &level);
        let mut levels = w.levels;
        if in_src >= INPUTS {
            levels = playback_hardware_writes(&st, out, in_src);
        }
        let mut db_pan = Vec::new();
        // Report dB/pan on MIX registers for hardware inputs only.
        let report_src = in_src;
        if report_src < INPUTS {
            db_pan.push((out as u8, report_src as u8, send));
            if st.sources.stereo[report_src] && report_src + 1 < INPUTS {
                db_pan.push((out as u8, (report_src + 1) as u8, send));
            }
        }
        st.rebuild_ui();
        (levels, db_pan)
    };

    for (out, s, lin) in level_writes {
        let reg = mix_level_reg(out, s)?;
        let raw = pack_mix_level(lin);
        write_reg(transport, reg, raw)?;
        note_pending(pending, reg, raw);
    }
    for (out, inn, send) in db_pan {
        let reg = mix_reg(out, inn)?;
        let db = crate::convert::mix_db_to_hardware(send.db);
        write_reg(transport, reg, db)?;
        note_pending(pending, reg, db);
        let pan = ((send.pan as u16) & 0x7fff) | 0x8000;
        write_reg(transport, reg, pan)?;
        note_pending(pending, reg, pan);
    }
    Ok(())
}

fn playback_hardware_writes(
    st: &crate::state::UcxiiState,
    output: usize,
    src: usize,
) -> Vec<(u8, u8, f32)> {
    let mut out = output;
    if st.mix.output_stereo[out] && out & 1 == 1 {
        out -= 1;
    }
    let mut in_src = src;
    if st.sources.stereo[in_src] && in_src & 1 == 1 {
        in_src -= 1;
    }
    let stereo_src = st.sources.stereo[in_src];
    let stereo_out = st.mix.output_stereo[out];
    let outs = if stereo_out { 2 } else { 1 };
    let srcs = if stereo_src { 2 } else { 1 };
    let mut writes = Vec::new();
    for o in 0..outs {
        for s in 0..srcs {
            let output = out + o;
            let source = in_src + s;
            if output < OUTPUTS && source < SOURCES {
                writes.push((
                    output as u8,
                    source as u8,
                    hardware_mix_gain(&st.mix, &st.sources, output, source),
                ));
            }
        }
    }
    writes
}

fn rewrite_playback_mix(
    transport: &mut dyn MidiTransport,
    shared: &Shared,
    pending: &mut Vec<(u16, i16, Instant)>,
    src: usize,
) -> Result<()> {
    let writes = {
        let st = shared.state.lock().unwrap();
        let mut writes = Vec::new();
        let pair = src & !1;
        let srcs = if st.sources.stereo[pair] { 2 } else { 1 };
        for out in 0..OUTPUTS {
            for s in 0..srcs {
                let source = pair + s;
                if source < SOURCES {
                    writes.push((
                        out as u8,
                        source as u8,
                        hardware_mix_gain(&st.mix, &st.sources, out, source),
                    ));
                }
            }
        }
        writes
    };
    write_mute_matrix(transport, pending, writes)
}

fn playback_fx_gain(st: &crate::state::UcxiiState, playback: usize, right_fx: bool) -> f32 {
    if playback >= OUTPUTS {
        return 0.0;
    }
    if st.sources.mute[INPUTS + playback] {
        return 0.0;
    }
    let stereo = st.sources.stereo[INPUTS + playback];
    let pair = playback & !1;
    let send_ch = if stereo { pair } else { playback };
    let db = st.playbacks[send_ch].fx_send_db;
    let mut gain = db_to_linear(db);
    if stereo {
        let left = playback == pair;
        if left == right_fx {
            gain = 0.0;
        }
    }
    if st.sources.phase[INPUTS + playback] {
        gain = -gain;
    }
    gain
}

fn write_playback_fx_channel(
    transport: &mut dyn MidiTransport,
    shared: &Shared,
    pending: &mut Vec<(u16, i16, Instant)>,
    playback: u8,
) -> Result<()> {
    let (left, right) = {
        let st = shared.state.lock().unwrap();
        (
            playback_fx_gain(&st, playback as usize, false),
            playback_fx_gain(&st, playback as usize, true),
        )
    };
    for (is_right, gain) in [(false, left), (true, right)] {
        let reg = playback_fx_reg(playback, is_right)?;
        let raw = pack_mix_level(gain);
        {
            let mut st = shared.state.lock().unwrap();
            st.registers.insert(reg, raw as i16);
        }
        write_reg(transport, reg, raw)?;
        note_pending(pending, reg, raw);
    }
    Ok(())
}

fn write_playback_fx_for_source(
    transport: &mut dyn MidiTransport,
    shared: &Shared,
    pending: &mut Vec<(u16, i16, Instant)>,
    src: usize,
) -> Result<()> {
    if src < INPUTS {
        return Ok(());
    }
    let playback = (src - INPUTS) as u8;
    write_playback_fx_channel(transport, shared, pending, playback)?;
    let stereo = {
        let st = shared.state.lock().unwrap();
        st.sources.stereo[src & !1]
    };
    if stereo {
        write_playback_fx_channel(transport, shared, pending, playback ^ 1)?;
    }
    Ok(())
}

fn do_set_playback_stereo(shared: &Shared, pair: u8, stereo: bool) -> Result<()> {
    if pair as usize + 1 >= OUTPUTS {
        return Err(Error::InvalidIndex);
    }
    let mut st = shared.state.lock().unwrap();
    let base = INPUTS + pair as usize;
    st.sources.stereo[base] = stereo;
    st.sources.stereo[base + 1] = stereo;
    st.rebuild_ui();
    Ok(())
}

fn do_set_playback_channel(
    transport: &mut dyn MidiTransport,
    shared: &Shared,
    ctl: Control,
    target: Target,
    value: &Value,
    pending: &mut Vec<(u16, i16, Instant)>,
) -> Result<()> {
    let Target::Playback(i) = target else {
        return Err(Error::InvalidControl);
    };
    if i as usize >= OUTPUTS {
        return Err(Error::InvalidIndex);
    }
    let src = INPUTS + i as usize;
    match ctl {
        Control::InputFxSend => {
            let db = value.as_f32()?;
            {
                let mut st = shared.state.lock().unwrap();
                st.playbacks[i as usize].fx_send_db = db;
                if st.sources.stereo[src] {
                    let other = (i ^ 1) as usize;
                    if other < OUTPUTS {
                        st.playbacks[other].fx_send_db = db;
                    }
                }
                st.rebuild_ui();
            }
            write_playback_fx_for_source(transport, shared, pending, src)?;
        }
        Control::InputPhase => {
            let on = value.as_bool()?;
            {
                let mut st = shared.state.lock().unwrap();
                st.sources.phase[src] = on;
                st.rebuild_ui();
            }
            rewrite_playback_mix(transport, shared, pending, src)?;
            write_playback_fx_channel(transport, shared, pending, i)?;
        }
        Control::InputMsProc => {
            let on = value.as_bool()?;
            {
                let mut st = shared.state.lock().unwrap();
                let pair = src & !1;
                st.sources.ms_proc[pair] = on;
                if pair + 1 < SOURCES {
                    st.sources.ms_proc[pair + 1] = on;
                }
                st.rebuild_ui();
            }
            rewrite_playback_mix(transport, shared, pending, src)?;
        }
        _ => return Err(Error::InvalidControl),
    }
    Ok(())
}

fn do_set_stereo(
    transport: &mut dyn MidiTransport,
    shared: &Shared,
    output_bus: bool,
    pair: u8,
    stereo: bool,
    pending: &mut Vec<(u16, i16, Instant)>,
) -> Result<()> {
    let pair = pair & !1;
    if output_bus {
        if pair as usize + 1 >= OUTPUTS {
            return Err(Error::InvalidIndex);
        }
        let mut regs = [0u16; 2];
        for i in 0..2 {
            regs[i] = ctl_to_reg(Control::OutputStereo, Target::Output(pair + i as u8))?;
        }
        {
            let mut st = shared.state.lock().unwrap();
            for reg in regs {
                st.registers.insert(reg, stereo as i16);
            }
            st.mix.output_stereo[pair as usize] = stereo;
            st.mix.output_stereo[pair as usize + 1] = stereo;
            st.rebuild_ui();
        }
        for reg in regs {
            write_reg(transport, reg, stereo as u16)?;
            note_pending(pending, reg, stereo as u16);
        }
    } else {
        if pair as usize + 1 >= INPUTS {
            return Err(Error::InvalidIndex);
        }
        let mut regs = [0u16; 2];
        for i in 0..2 {
            regs[i] = ctl_to_reg(Control::InputStereo, Target::Input(pair + i as u8))?;
        }
        {
            let mut st = shared.state.lock().unwrap();
            for reg in regs {
                st.registers.insert(reg, stereo as i16);
            }
            st.sources.stereo[pair as usize] = stereo;
            st.sources.stereo[pair as usize + 1] = stereo;
            st.rebuild_ui();
        }
        for reg in regs {
            write_reg(transport, reg, stereo as u16)?;
            note_pending(pending, reg, stereo as u16);
        }
    }
    Ok(())
}

fn do_set_name(
    transport: &mut dyn MidiTransport,
    shared: &Shared,
    target: Target,
    name: &str,
    pending: &mut Vec<(u16, i16, Instant)>,
) -> Result<()> {
    let base = ctl_to_reg(Control::Name, target)?;
    let words = pack_name(name);
    {
        let mut st = shared.state.lock().unwrap();
        match target {
            Target::Input(i) if (i as usize) < INPUTS => {
                st.input_names[i as usize] = name.chars().take(11).collect()
            }
            Target::Output(i) if (i as usize) < OUTPUTS => {
                st.output_names[i as usize] = name.chars().take(11).collect()
            }
            _ => return Err(Error::InvalidControl),
        }
        for (i, w) in words.iter().enumerate() {
            st.registers.insert(base + i as u16, *w as i16);
        }
        st.rebuild_ui();
    }
    for (i, w) in words.iter().enumerate() {
        write_reg(transport, base + i as u16, *w)?;
        note_pending(pending, base + i as u16, *w);
    }
    Ok(())
}

fn do_durec(
    transport: &mut dyn MidiTransport,
    cmd: DurecCommand,
    pending: &mut Vec<(u16, i16, Instant)>,
) -> Result<()> {
    let (reg, val) = match cmd {
        DurecCommand::Play => (0x3e9a, 0x8123),
        DurecCommand::Stop => (0x3e9a, 0x8120),
        DurecCommand::Record => (0x3e9a, 0x8122),
        DurecCommand::Delete(i) => (0x3e9b, 0x8000 | i),
        DurecCommand::Select(i) => (0x3e9c, 0x8000 | i),
        DurecCommand::Seek(v) => (0x3e9d, v),
        DurecCommand::PlayMode(v) => (0x3ea0, v),
    };
    write_reg(transport, reg, val)?;
    note_pending(pending, reg, val);
    Ok(())
}

fn note_pending(pending: &mut Vec<(u16, i16, Instant)>, reg: u16, raw: u16) {
    pending.retain(|(pending_reg, _, _)| *pending_reg != reg);
    pending.push((reg, raw as i16, Instant::now()));
}

fn stale_pending_read(pending: &mut Vec<(u16, i16, Instant)>, reg: u16, val: i16) -> bool {
    let key = pending_reg(reg);
    if let Some((_, expected, _)) = pending
        .iter()
        .find(|(pending_reg, _, _)| *pending_reg == key)
    {
        if *expected != val {
            return true;
        }
        pending.retain(|(pending_reg, _, _)| *pending_reg != key);
    }
    false
}

fn handle_frame(shared: &Shared, frame: &[u8], pending: &mut Vec<(u16, i16, Instant)>) {
    let Ok((sub, words)) = decode_rme_packet(frame) else {
        return;
    };
    match sub {
        0 => {
            let mut events = Vec::new();
            {
                let mut st = shared.state.lock().unwrap();
                for w in words {
                    match decode_register_word(w) {
                        Ok((reg, val)) => {
                            if stale_pending_read(pending, reg, val) {
                                continue;
                            }
                            events.extend(st.apply_register(reg, val));
                            store_register_pair(&mut st, reg, val);
                        }
                        Err(_) => {}
                    }
                }
                st.apply_restore(&shared.restore);
                let mut pending = shared.restore_after_refresh.lock().unwrap();
                if *pending {
                    events.push(Event::Refreshed);
                    *pending = false;
                }
            }
            for e in events {
                emit(shared, e);
            }
        }
        1 | 2 | 3 | 4 | 5 => handle_levels(shared, sub, &words),
        _ => {}
    }
}

fn handle_levels(shared: &Shared, subid: u8, payload: &[u32]) {
    if payload.len() % 3 != 0 {
        return;
    }
    let n = payload.len() / 3;
    let mut st = shared.state.lock().unwrap();
    for i in 0..n {
        let rms = payload[i * 3] as u64 | ((payload[i * 3 + 1] as u64) << 32);
        let peak = payload[i * 3 + 2];
        match subid {
            4 => {
                if i < 22 {
                    st.input_peak_pre[i] = peak;
                    st.input_rms_pre[i] = rms;
                }
            }
            5 => {
                if i < 22 {
                    st.output_peak_pre[i] = peak;
                    st.output_rms_pre[i] = rms;
                }
            }
            1 => {
                if i < INPUTS {
                    st.input_meters[i].peak_db = crate::convert::meter_peak_db(peak);
                    st.input_meters[i].rms_db = crate::convert::meter_rms_db(rms);
                    st.input_meters[i].peak_fx_db =
                        crate::convert::meter_peak_db(st.input_peak_pre[i]);
                    st.input_meters[i].rms_fx_db =
                        crate::convert::meter_rms_db(st.input_rms_pre[i]);
                    st.input_meters[i].clip = (peak & st.input_peak_pre[i] & 1) != 0;
                }
            }
            2 => {
                if i < OUTPUTS {
                    st.playback_meters[i].peak_db = crate::convert::meter_peak_db(peak);
                    st.playback_meters[i].rms_db = crate::convert::meter_rms_db(rms);
                    st.playback_meters[i].clip = (peak & 1) != 0;
                }
            }
            3 => {
                if i < OUTPUTS {
                    st.output_meters[i].peak_db = crate::convert::meter_peak_db(peak);
                    st.output_meters[i].rms_db = crate::convert::meter_rms_db(rms);
                    st.output_meters[i].peak_fx_db =
                        crate::convert::meter_peak_db(st.output_peak_pre[i]);
                    st.output_meters[i].rms_fx_db =
                        crate::convert::meter_rms_db(st.output_rms_pre[i]);
                    st.output_meters[i].clip = (peak & st.output_peak_pre[i] & 1) != 0;
                }
            }
            _ => {}
        }
    }
    drop(st);
    emit(shared, Event::Meters);
}

/// Convenience: open a fake device session for tests.
pub fn open_fake(handle: FakeHandle, opts: SessionOptions) -> Result<Session> {
    let dev = FakeDevice::new(handle.clone());
    open_with(Box::new(dev), opts, Some(handle))
}

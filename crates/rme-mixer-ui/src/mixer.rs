//! Wired UCX II mixer window. Uses the approved strip and pop-out controls.

use std::time::{Duration, Instant};

use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::label::Label;
use gpui_kit::component::select::{SearchableVec, Select, SelectEvent, SelectState};
use gpui_kit::component::{
    ActiveTheme, Disableable as _, IndexPath, Sizable as _, Theme, ThemeMode,
};
use gpui_kit::*;
use rme_ucxii::{DeviceId, MeterDemand, UcxiiState};

use crate::bind::{
    apply_writes_locally, capture_routing, category_for, clock_hardware_from_snapshot,
    control_room_from_snapshot, keep_saved_playback_mix, live_from_config, live_from_snapshot,
    main_out_labels, pair_names, record_mix_writes, reverb_echo_from_snapshot,
    room_eq_from_snapshot, room_eq_restore, saved_from_room_eq, submix_labels, submix_output_index,
    submix_slot_for_output, writes_for_clock_hardware, writes_for_control_room, writes_for_edit,
    writes_for_invalid_room_eq_enable, writes_for_reverb_echo, writes_for_room_eq,
    ClockHardwareLive, ControlRoomLive, ReverbEchoLive, RoomEqLive, RowKind, WriteOp,
};
use crate::config::{load as load_config, save as save_config, MixerConfig};
use crate::globals::{GlobalsPanel, GlobalsPanelEvent};
use crate::globals::{PANEL_WIDTH, SCROLLBAR_GUTTER};
use crate::host::{saved_port_matches, HostEvent, MeterPeaks, SessionHost};
use crate::live::StripLive;
use crate::scale::{
    fit_scale, scaled_px, strip_column_width, window_scale, BASE_REM_PX, MIXER_DESIGN_HEIGHT,
    MIXER_DESIGN_WIDTH, MIXER_ROW_GAP,
};
use crate::strip::{ChannelStrip, ChannelStripEvent};

/// Fits the longest Submix label, `Phones 7/8`, plus the chevron.
const SUBMIX_WIDTH: Pixels = px(140.);

struct RowStrip {
    row: RowKind,
    pair: usize,
    strip: Entity<ChannelStrip>,
    last: StripLive,
    held: Option<(StripLive, Instant)>,
}

const HOLD_LOCAL_EDIT: Duration = Duration::from_millis(500);

#[derive(Clone, Debug, PartialEq)]
struct StripScaleCache {
    viewport: (f32, f32),
    window_scale: f32,
    layout: Vec<(bool, [Option<crate::strip::PopoutKind>; 3])>,
    strip_scale: f32,
}

pub struct MixerApp {
    strips: Vec<RowStrip>,
    submix: Entity<SelectState<SearchableVec<&'static str>>>,
    globals: Entity<GlobalsPanel>,
    config: MixerConfig,
    snapshot: Option<UcxiiState>,
    status: SharedString,
    host: SessionHost,
    devices: Vec<DeviceId>,
    opened: Option<DeviceId>,
    clock_live: ClockHardwareLive,
    clock_held: Option<(ClockHardwareLive, Instant)>,
    fx_live: ReverbEchoLive,
    fx_held: Option<(ReverbEchoLive, Instant)>,
    control_room_live: ControlRoomLive,
    control_room_held: Option<(ControlRoomLive, Instant)>,
    room_eq_live: RoomEqLive,
    room_eq_held: Option<(RoomEqLive, Instant)>,
    room_eq_restore_pending: bool,
    applying: bool,
    pending_apply: bool,
    persist_dirty: bool,
    routing_input: bool,
    routing_playback: bool,
    pending_window_bounds: Option<(f32, f32, f32, f32)>,
    window_bounds_changed_at: Option<Instant>,
    strip_scale_cache: Option<StripScaleCache>,
    controls_ready: bool,
    /// Window is minimized or otherwise not presented.
    window_hidden: bool,
    /// Later tray mode sets this. Hidden if either flag is set.
    tray_hidden: bool,
    _subscriptions: Vec<Subscription>,
    _poll: Task<()>,
}

impl MixerApp {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let config = load_config();
        apply_theme(config.dark, window, cx);
        let mut strips = Vec::new();
        for row in [RowKind::Input, RowKind::Playback, RowKind::Output] {
            for pair in 0..row.pair_count() {
                let (left, right) = pair_names(row, pair, None);
                let category = category_for(row, pair);
                let id = format!("{row:?}-{pair}");
                let live = live_from_config(row, pair, &config);
                let strip = cx.new(|cx| {
                    let mut strip = ChannelStrip::new(
                        id,
                        category,
                        left,
                        right,
                        live.stereo,
                        live.left_db,
                        live.right_db,
                        window,
                        cx,
                    );
                    strip.apply_live(&live, window, cx);
                    strip.set_interactive(false, cx);
                    strip
                });
                strips.push(RowStrip {
                    row,
                    pair,
                    strip,
                    last: live,
                    held: None,
                });
            }
        }

        let labels = submix_labels();
        let bus = submix_slot_for_output(config.submix);
        let submix = cx.new(|cx| {
            SelectState::new(
                SearchableVec::new(labels),
                Some(IndexPath::new(bus)),
                window,
                cx,
            )
        });
        let submix_observe = cx.subscribe(&submix, |this, _, event, cx| {
            let SelectEvent::Confirm(value) = event;
            if !this.controls_ready {
                return;
            }
            if let Some(name) = value {
                if let Some(index) = submix_labels().iter().position(|label| label == name) {
                    this.config.submix = submix_output_index(index);
                    this.persist_dirty = true;
                    this.pending_apply = true;
                    this.flush_config();
                }
            }
            cx.notify();
        });

        let globals = cx.new(|cx| {
            let mut panel = GlobalsPanel::new(config.right_panel, window, cx);
            panel.set_locked(true, cx);
            panel
        });
        let globals_observe = cx.subscribe(&globals, |this, _, event, cx| {
            this.on_globals_event(event, cx);
        });

        let window_hidden = !window.is_visible();
        let tray_hidden = false;
        let visibility = cx.observe_window_visibility(window, |this, visibility, _, cx| {
            this.set_window_hidden(!visibility.is_visible(), cx);
        });

        let mut subscriptions = vec![submix_observe, globals_observe, visibility];
        for (index, row) in strips.iter().enumerate() {
            subscriptions.push(cx.subscribe(&row.strip, move |this, _, event, cx| {
                this.on_strip_event(index, event, cx);
            }));
        }

        let routing_input = config
            .routing
            .as_ref()
            .and_then(|routing| routing.input_sends())
            .is_some();
        let routing_playback = config
            .routing
            .as_ref()
            .and_then(|routing| routing.playback_sends())
            .is_some();
        let room_eq_live = room_eq_restore(&UcxiiState::new(), config.room_eq.as_ref()).0;
        for row in &strips {
            if row.row != RowKind::Output {
                continue;
            }
            let out = row.pair * 2;
            let left = room_eq_live.outputs[out].clone();
            let right = room_eq_live.outputs[out + 1].clone();
            row.strip.update(cx, |strip, cx| {
                strip.apply_room_eq(left.clone(), left, right, window, cx);
            });
        }

        let host = SessionHost::start(config.clone());
        host.set_meter_demand(meter_demand_for(window_hidden || tray_hidden, false, false));

        let poll = cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(40))
                .await;
            if this.update(cx, |this, cx| this.drain_host(cx)).is_err() {
                break;
            }
        });

        Self {
            strips,
            submix,
            globals,
            config,
            snapshot: None,
            status: "Looking for Fireface UCX II…".into(),
            host,
            devices: Vec::new(),
            opened: None,
            clock_live: ClockHardwareLive::default(),
            clock_held: None,
            fx_live: ReverbEchoLive::default(),
            fx_held: None,
            control_room_live: ControlRoomLive::default(),
            control_room_held: None,
            room_eq_live,
            room_eq_held: None,
            room_eq_restore_pending: true,
            applying: false,
            pending_apply: false,
            persist_dirty: false,
            routing_input,
            routing_playback,
            pending_window_bounds: None,
            window_bounds_changed_at: None,
            strip_scale_cache: None,
            controls_ready: false,
            window_hidden,
            tray_hidden,
            _subscriptions: subscriptions,
            _poll: poll,
        }
    }

    fn drain_host(&mut self, cx: &mut Context<Self>) {
        let mut needs_frame = false;
        let mut meters = None;
        for event in self.host.poll() {
            match event {
                HostEvent::Status(status) => {
                    if status.starts_with("Disconnected")
                        || status.starts_with("Looking")
                        || status.starts_with("Reconnecting")
                    {
                        self.set_controls_ready(false, cx);
                    }
                    self.status = status.into();
                    needs_frame = true;
                }
                HostEvent::Devices(devices) => {
                    self.devices = devices;
                    self.pending_apply = true;
                    needs_frame = true;
                }
                HostEvent::Opened(id) => {
                    self.opened = Some(id.clone());
                    self.room_eq_restore_pending = true;
                    if !self.config.has_saved_midi() || saved_port_matches(&self.config, &id) {
                        self.config
                            .remember_midi_port(id.serial.as_deref(), &id.name, &id.hw_name);
                        self.host.set_config(self.config.clone());
                        self.persist_dirty = true;
                    }
                    self.pending_apply = true;
                    needs_frame = true;
                }
                HostEvent::Snapshot(snap) => {
                    if !self.any_fader_dragging(cx) {
                        self.remember_routing(&snap);
                    }
                    let connected = snap.connected;
                    self.snapshot = Some(*snap);
                    self.pending_apply = true;
                    if connected {
                        self.controls_ready = true;
                    } else {
                        self.controls_ready = false;
                    }
                    meters = None;
                    needs_frame = true;
                }
                HostEvent::Meters(peaks) => {
                    meters = Some(peaks);
                }
            }
        }
        if let Some(peaks) = meters {
            if self.pending_apply {
                self.store_meter_peaks(&peaks);
            } else if self.apply_meter_peaks(&peaks, cx) {
                needs_frame = true;
            }
        }
        if self.settle_window_bounds() {
            needs_frame = true;
        }
        if self.holds_expired() {
            self.pending_apply = true;
            needs_frame = true;
        }
        if !self.any_fader_dragging(cx) {
            if let Some(snap) = self.snapshot.clone() {
                self.remember_routing(&snap);
            }
        }
        if self.persist_dirty && !self.any_fader_dragging(cx) {
            self.flush_config();
        }
        if needs_frame || self.pending_apply {
            cx.notify();
        }
    }

    fn store_meter_peaks(&mut self, peaks: &MeterPeaks) {
        let Some(snap) = self.snapshot.as_mut() else {
            return;
        };
        for (meter, peak) in snap.input_meters.iter_mut().zip(peaks.input) {
            meter.peak_db = peak;
        }
        for (meter, peak) in snap.playback_meters.iter_mut().zip(peaks.playback) {
            meter.peak_db = peak;
        }
        for (meter, peak) in snap.output_meters.iter_mut().zip(peaks.output) {
            meter.peak_db = peak;
        }
    }

    fn apply_meter_peaks(&mut self, peaks: &MeterPeaks, cx: &mut Context<Self>) -> bool {
        self.store_meter_peaks(peaks);
        let mut changed = false;
        for row in &mut self.strips {
            let left = row.pair * 2;
            let right = left + 1;
            let (peak_l, peak_r) = match row.row {
                RowKind::Input => (peaks.input[left], peaks.input[right]),
                RowKind::Playback => (peaks.playback[left], peaks.playback[right]),
                RowKind::Output => (peaks.output[left], peaks.output[right]),
            };
            if row.last.peak_l == peak_l && row.last.peak_r == peak_r {
                continue;
            }
            row.strip.update(cx, |strip, cx| {
                strip.set_peaks(peak_l, peak_r, cx);
            });
            row.last.peak_l = peak_l;
            row.last.peak_r = peak_r;
            changed = true;
        }
        changed
    }

    fn holds_expired(&self) -> bool {
        let expired = |at: Instant| at.elapsed() >= HOLD_LOCAL_EDIT;
        self.strips
            .iter()
            .any(|row| row.held.as_ref().is_some_and(|(_, at)| expired(*at)))
            || self.clock_held.as_ref().is_some_and(|(_, at)| expired(*at))
            || self.fx_held.as_ref().is_some_and(|(_, at)| expired(*at))
            || self
                .control_room_held
                .as_ref()
                .is_some_and(|(_, at)| expired(*at))
            || self
                .room_eq_held
                .as_ref()
                .is_some_and(|(_, at)| expired(*at))
    }

    fn apply_snapshot(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_midi_panel(window, cx);
        let Some(snap) = self.snapshot.clone() else {
            self.pending_apply = false;
            return;
        };
        self.applying = true;
        self.apply_clock_hardware(&snap, window, cx);
        self.apply_reverb_echo(&snap, window, cx);
        self.apply_control_room(&snap, window, cx);
        self.globals.update(cx, |panel, cx| {
            panel.apply_durec(snap.durec.clone(), window, cx);
        });
        let submix = self.config.submix.min(19) as usize;
        let submix_stereo = snap.mix.output_stereo[submix] || snap.outputs[submix].stereo;
        for row in &mut self.strips {
            if matches!(row.row, RowKind::Input | RowKind::Playback) {
                row.strip.update(cx, |strip, cx| {
                    strip.set_submix_stereo(submix_stereo, cx);
                });
            }
            let mut live = live_from_snapshot(row.row, row.pair, &snap, &self.config);
            if row.row == RowKind::Playback {
                keep_saved_playback_mix(&mut live, row.pair, &self.config);
            }
            if let Some((held, at)) = row.held.clone() {
                if at.elapsed() < HOLD_LOCAL_EDIT && !live.same_controls(&held) {
                    let peak_l = live.peak_l;
                    let peak_r = live.peak_r;
                    live = held;
                    live.peak_l = peak_l;
                    live.peak_r = peak_r;
                } else {
                    row.held = None;
                }
            }
            let (left, right) = pair_names(row.row, row.pair, Some(&snap));
            let current = row.strip.read(cx).live(cx);
            row.strip
                .read(cx)
                .keep_dragged_sliders(&mut live, &current, cx);
            let mut controls = live.clone();
            controls.peak_l = row.last.peak_l;
            controls.peak_r = row.last.peak_r;
            let peaks_changed = live.peak_l != row.last.peak_l || live.peak_r != row.last.peak_r;
            let controls_changed = controls != row.last;
            row.strip.update(cx, |strip, cx| {
                strip.set_names(left, right, cx);
                if controls_changed {
                    strip.apply_live(&live, window, cx);
                } else if peaks_changed {
                    strip.set_peaks(live.peak_l, live.peak_r, cx);
                }
            });
            row.last = row.strip.read(cx).live(cx);
        }
        self.apply_room_eq(&snap, window, cx);
        self.set_controls_ready(self.controls_ready && snap.connected, cx);
        self.applying = false;
        self.pending_apply = false;
        self.refresh_meter_demand(cx);
    }

    fn set_controls_ready(&mut self, ready: bool, cx: &mut Context<Self>) {
        self.controls_ready = ready;
        for row in &self.strips {
            row.strip
                .update(cx, |strip, cx| strip.set_interactive(ready, cx));
        }
        self.globals
            .update(cx, |panel, cx| panel.set_locked(!ready, cx));
    }

    fn on_strip_event(&mut self, index: usize, event: &ChannelStripEvent, cx: &mut Context<Self>) {
        if self.applying || !self.controls_ready {
            return;
        }
        if matches!(event, ChannelStripEvent::Selected) {
            for (i, row) in self.strips.iter().enumerate() {
                row.strip
                    .update(cx, |strip, cx| strip.set_selected(i == index, cx));
            }
            return;
        }
        if !matches!(
            event,
            ChannelStripEvent::Edited | ChannelStripEvent::Popout(_)
        ) {
            return;
        }
        let live = self.strips[index].strip.read(cx).live(cx);
        let before = self.strips[index].last.clone();
        if matches!(event, ChannelStripEvent::Popout(_)) {
            self.refresh_meter_demand(cx);
        }
        if self.strips[index].row == RowKind::Output {
            self.commit_room_eq_from_strips(cx);
        }
        if live == before {
            return;
        }
        let config_before = self.config.clone();
        let writes = writes_for_edit(
            self.strips[index].row,
            self.strips[index].pair,
            &before,
            &live,
            self.snapshot.as_ref(),
            &mut self.config,
        );
        self.strips[index].held = Some((live.clone(), Instant::now()));
        self.strips[index].last = live;
        if let Some(snap) = self.snapshot.as_mut() {
            apply_writes_locally(snap, &writes);
        }
        if writes
            .iter()
            .any(|write| matches!(write, WriteOp::Mix { .. }))
        {
            match self.strips[index].row {
                RowKind::Input => self.routing_input = true,
                RowKind::Playback => self.routing_playback = true,
                RowKind::Output => {}
            }
            let mut routing = self.config.routing.clone().unwrap_or_default();
            record_mix_writes(&mut routing, self.snapshot.as_ref(), &writes);
            if !routing.is_empty() {
                self.config.routing = Some(routing.clone());
                self.host.set_config(self.config.clone());
                self.persist_dirty = true;
            }
        }
        self.host.send_writes(writes);
        if self.config != config_before {
            self.host.set_config(self.config.clone());
            self.persist_dirty = true;
        }
        cx.notify();
    }

    fn on_globals_event(&mut self, event: &GlobalsPanelEvent, cx: &mut Context<Self>) {
        if self.applying || !self.controls_ready {
            return;
        }
        match event {
            GlobalsPanelEvent::Midi(label) => {
                let Some(id) = self.globals.read(cx).device_for_label(label) else {
                    return;
                };
                if self
                    .opened
                    .as_ref()
                    .is_some_and(|opened| saved_port_matches_ids(opened, &id))
                    && saved_port_matches(&self.config, &id)
                {
                    return;
                }
                self.config
                    .remember_midi_port(id.serial.as_deref(), &id.name, &id.hw_name);
                self.host.set_config(self.config.clone());
                self.persist_dirty = true;
                self.flush_config();
                self.status = format!("Opening {}…", id).into();
            }
            GlobalsPanelEvent::Durec(cmd) => {
                let writes = vec![WriteOp::Durec(*cmd)];
                if let Some(snap) = self.snapshot.as_mut() {
                    apply_writes_locally(snap, &writes);
                }
                self.host.send_writes(writes);
            }
            GlobalsPanelEvent::Sections(open) => {
                if self.config.right_panel != *open {
                    self.config.right_panel = *open;
                    self.host.set_config(self.config.clone());
                    self.persist_dirty = true;
                    self.flush_config();
                }
            }
            GlobalsPanelEvent::Edited => {
                let live = self.globals.read(cx).live();
                let fx = self.globals.read(cx).fx_live(cx);
                let control_room = self.globals.read(cx).control_room_live(cx);
                let clock_changed = !live.same_controls(&self.clock_live);
                let fx_changed = !fx.same_controls(&self.fx_live);
                let control_room_changed = !control_room.same_controls(&self.control_room_live);
                if !clock_changed && !fx_changed && !control_room_changed {
                    return;
                }
                let mut writes = Vec::new();
                if clock_changed {
                    writes.extend(writes_for_clock_hardware(&self.clock_live, &live));
                    self.clock_held = Some((live.clone(), Instant::now()));
                    self.clock_live = live;
                }
                if fx_changed {
                    writes.extend(writes_for_reverb_echo(&self.fx_live, &fx));
                    self.fx_held = Some((fx.clone(), Instant::now()));
                    self.fx_live = fx;
                }
                if control_room_changed {
                    writes.extend(writes_for_control_room(
                        &self.control_room_live,
                        &control_room,
                    ));
                    self.control_room_held = Some((control_room.clone(), Instant::now()));
                    self.control_room_live = control_room;
                }
                if let Some(snap) = self.snapshot.as_mut() {
                    apply_writes_locally(snap, &writes);
                }
                self.host.send_writes(writes);
            }
        }
        cx.notify();
    }

    fn apply_clock_hardware(
        &mut self,
        snap: &UcxiiState,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut live = clock_hardware_from_snapshot(snap);
        if let Some((held, at)) = self.clock_held.clone() {
            if at.elapsed() < HOLD_LOCAL_EDIT && !live.same_controls(&held) {
                live.clock_source = held.clock_source;
                live.wck_out = held.wck_out;
                live.wck_single = held.wck_single;
                live.wck_term = held.wck_term;
                live.optical_out = held.optical_out;
                live.spdif_out = held.spdif_out;
                live.cc_mix = held.cc_mix;
                live.standalone_midi = held.standalone_midi;
                live.standalone_arc = held.standalone_arc;
                live.lock_keys = held.lock_keys;
                live.remap_keys = held.remap_keys;
            } else {
                self.clock_held = None;
            }
        }
        if live != self.clock_live {
            self.globals.update(cx, |panel, cx| {
                panel.apply_live(&live, window, cx);
            });
            self.clock_live = live;
        }
    }

    fn apply_reverb_echo(
        &mut self,
        snap: &UcxiiState,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut live = reverb_echo_from_snapshot(snap);
        if let Some((held, at)) = self.fx_held.clone() {
            if at.elapsed() < HOLD_LOCAL_EDIT && !live.same_controls(&held) {
                live = held;
            } else {
                self.fx_held = None;
            }
        }
        self.globals.read(cx).keep_dragged_fx(&mut live, cx);
        if live != self.fx_live {
            self.globals.update(cx, |panel, cx| {
                panel.apply_fx(&live, window, cx);
            });
            self.fx_live = live;
        }
    }

    fn apply_control_room(
        &mut self,
        snap: &UcxiiState,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let labels = main_out_labels(Some(snap));
        if self.globals.read(cx).main_out_labels(cx) != labels {
            self.globals.update(cx, |panel, cx| {
                panel.set_main_out_labels(labels, window, cx);
            });
        }
        let mut live = control_room_from_snapshot(snap);
        if let Some((held, at)) = self.control_room_held.clone() {
            if at.elapsed() < HOLD_LOCAL_EDIT && !live.same_controls(&held) {
                live = held;
            } else {
                self.control_room_held = None;
            }
        }
        self.globals
            .read(cx)
            .keep_dragged_control_room(&mut live, cx);
        if live != self.control_room_live {
            self.globals.update(cx, |panel, cx| {
                panel.apply_control_room(&live, window, cx);
            });
            self.control_room_live = live;
        }
    }

    fn apply_room_eq(&mut self, snap: &UcxiiState, window: &mut Window, cx: &mut Context<Self>) {
        let (mut live, missing) = room_eq_restore(snap, self.config.room_eq.as_ref());
        if let Some((held, at)) = self.room_eq_held.clone() {
            if at.elapsed() < HOLD_LOCAL_EDIT && !live.same_controls(&held) {
                live = held;
            } else {
                self.room_eq_held = None;
            }
        }
        self.keep_dragged_room_eq(&mut live, cx);
        if missing && self.room_eq_restore_pending && self.config.room_eq.is_some() {
            let dumped = room_eq_from_snapshot(snap);
            let mut writes = writes_for_room_eq(&dumped, &live);
            writes.extend(writes_for_invalid_room_eq_enable(snap, &live));
            if !writes.is_empty() {
                if let Some(snap) = self.snapshot.as_mut() {
                    apply_writes_locally(snap, &writes);
                }
                self.host.send_writes(writes);
            }
            self.room_eq_restore_pending = false;
        } else if !missing {
            self.room_eq_restore_pending = false;
            let saved = saved_from_room_eq(&live);
            if self.config.room_eq.as_ref() != Some(&saved) {
                self.config.room_eq = Some(saved);
                self.persist_dirty = true;
            }
        }
        self.push_room_eq_to_strips(&live, window, cx);
        self.room_eq_live = live;
    }

    fn keep_dragged_room_eq(&self, live: &mut RoomEqLive, cx: &App) {
        for row in &self.strips {
            if row.row != RowKind::Output {
                continue;
            }
            let (stereo, left, right) = row.strip.read(cx).room_eq_channels(cx);
            let mut next_stereo = stereo.clone();
            let mut next_left = left.clone();
            let mut next_right = right.clone();
            row.strip.read(cx).keep_dragged_room_eq(
                &mut next_stereo,
                &mut next_left,
                &mut next_right,
                &stereo,
                &left,
                &right,
                cx,
            );
            let out = row.pair * 2;
            if row.strip.read(cx).live(cx).stereo {
                live.outputs[out] = next_stereo.clone();
                live.outputs[out + 1] = next_stereo;
            } else {
                live.outputs[out] = next_left;
                live.outputs[out + 1] = next_right;
            }
        }
    }

    fn room_eq_from_strips(&self, cx: &App) -> RoomEqLive {
        let mut live = self.room_eq_live.clone();
        for row in &self.strips {
            if row.row != RowKind::Output {
                continue;
            }
            let stereo = row.strip.read(cx).live(cx).stereo;
            let (stereo_eq, left_eq, right_eq) = row.strip.read(cx).room_eq_channels(cx);
            let out = row.pair * 2;
            if stereo {
                live.outputs[out] = stereo_eq.clone();
                live.outputs[out + 1] = stereo_eq;
            } else {
                live.outputs[out] = left_eq;
                live.outputs[out + 1] = right_eq;
            }
        }
        live
    }

    fn push_room_eq_to_strips(
        &mut self,
        live: &RoomEqLive,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for row in &self.strips {
            if row.row != RowKind::Output {
                continue;
            }
            let out = row.pair * 2;
            let left = live.outputs[out].clone();
            let right = live.outputs[out + 1].clone();
            row.strip.update(cx, |strip, cx| {
                strip.apply_room_eq(left.clone(), left, right, window, cx);
            });
        }
    }

    fn commit_room_eq_from_strips(&mut self, cx: &mut Context<Self>) {
        let room_eq = self.room_eq_from_strips(cx);
        if room_eq.same_controls(&self.room_eq_live) {
            return;
        }
        let writes = writes_for_room_eq(&self.room_eq_live, &room_eq);
        self.room_eq_held = Some((room_eq.clone(), Instant::now()));
        self.room_eq_live = room_eq;
        self.config.room_eq = Some(saved_from_room_eq(&self.room_eq_live));
        self.persist_dirty = true;
        if let Some(snap) = self.snapshot.as_mut() {
            apply_writes_locally(snap, &writes);
        }
        self.host.send_writes(writes);
    }

    fn sync_midi_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let selected = self.opened.clone().or_else(|| {
            self.devices
                .iter()
                .find(|id| saved_port_matches(&self.config, id))
                .cloned()
        });
        let devices = self.devices.clone();
        self.globals.update(cx, |panel, cx| {
            panel.set_devices(devices, selected.as_ref(), window, cx);
        });
    }

    fn hidden(&self) -> bool {
        self.window_hidden || self.tray_hidden
    }

    fn set_window_hidden(&mut self, hidden: bool, cx: &mut Context<Self>) {
        if self.window_hidden == hidden {
            return;
        }
        self.window_hidden = hidden;
        self.refresh_meter_demand(cx);
    }

    /// Later tray mode calls this so meters pause on the same hidden state.
    #[allow(dead_code)]
    fn set_tray_hidden(&mut self, hidden: bool, cx: &mut Context<Self>) {
        if self.tray_hidden == hidden {
            return;
        }
        self.tray_hidden = hidden;
        self.refresh_meter_demand(cx);
    }

    fn refresh_meter_demand(&self, cx: &App) {
        let dynamics = self
            .strips
            .iter()
            .any(|row| row.strip.read(cx).dynamics_open());
        let connected = self.snapshot.as_ref().is_some_and(|snap| snap.connected);
        self.host
            .set_meter_demand(meter_demand_for(self.hidden(), dynamics, connected));
    }

    fn any_fader_dragging(&self, cx: &App) -> bool {
        self.globals.read(cx).fx_slider_dragging(cx)
            || self.globals.read(cx).control_room_slider_dragging(cx)
            || self
                .strips
                .iter()
                .any(|row| row.strip.read(cx).fader_dragging(cx))
    }

    fn remember_routing(&mut self, snap: &UcxiiState) {
        if !self.routing_input && !self.routing_playback {
            return;
        }
        let mut next = capture_routing(
            snap,
            self.config.routing.as_ref(),
            self.routing_input,
            self.routing_playback,
        );
        if self.routing_playback && playback_snapshot_blank(snap) {
            if let Some(saved) = self
                .config
                .routing
                .as_ref()
                .and_then(|routing| routing.playback.clone())
            {
                next.playback = Some(saved);
            }
        }
        if self.config.routing.as_ref() != Some(&next) {
            self.config.routing = Some(next.clone());
            self.host.set_config(self.config.clone());
            self.persist_dirty = true;
        }
    }

    fn flush_config(&mut self) {
        if save_config(&self.config).is_ok() {
            self.persist_dirty = false;
        }
    }

    fn remember_window_bounds(&mut self, window: &Window) {
        let bounds = window.window_bounds().get_bounds();
        let next = (
            f32::from(bounds.origin.x),
            f32::from(bounds.origin.y),
            f32::from(bounds.size.width),
            f32::from(bounds.size.height),
        );
        if self.pending_window_bounds == Some(next) {
            return;
        }
        let saved = (
            self.config.window_x,
            self.config.window_y,
            self.config.window_width,
            self.config.window_height,
        );
        if saved == (Some(next.0), Some(next.1), Some(next.2), Some(next.3))
            && self.pending_window_bounds.is_none()
        {
            return;
        }
        self.pending_window_bounds = Some(next);
        self.window_bounds_changed_at = Some(Instant::now());
    }

    fn settle_window_bounds(&mut self) -> bool {
        let Some(changed_at) = self.window_bounds_changed_at else {
            return false;
        };
        if changed_at.elapsed() < Duration::from_millis(250) {
            return false;
        }
        let Some((x, y, width, height)) = self.pending_window_bounds else {
            return false;
        };
        self.window_bounds_changed_at = None;
        self.pending_window_bounds = None;
        if self.config.window_x == Some(x)
            && self.config.window_y == Some(y)
            && self.config.window_width == Some(width)
            && self.config.window_height == Some(height)
        {
            return false;
        }
        self.config.window_x = Some(x);
        self.config.window_y = Some(y);
        self.config.window_width = Some(width);
        self.config.window_height = Some(height);
        self.persist_dirty = true;
        true
    }

    fn row_strips(&self, row: RowKind) -> impl Iterator<Item = Entity<ChannelStrip>> + '_ {
        self.strips
            .iter()
            .filter(move |item| item.row == row)
            .map(|item| item.strip.clone())
    }
}

impl Render for MixerApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.pending_apply {
            self.apply_snapshot(window, cx);
        }
        self.set_window_hidden(!window.is_visible(), cx);
        let viewport = window.viewport_size();
        let scale = window_scale(viewport, MIXER_DESIGN_WIDTH, MIXER_DESIGN_HEIGHT);
        let strip_scale = self.cached_strip_scale(viewport, scale, cx);
        window.set_rem_size(px(BASE_REM_PX * scale));
        for row in &self.strips {
            row.strip
                .update(cx, |strip, cx| strip.set_ui_scale(strip_scale, cx));
        }
        self.globals
            .update(cx, |panel, cx| panel.set_ui_scale(scale, cx));
        let theme = cx.theme();
        self.remember_window_bounds(window);
        div()
            .flex()
            .flex_row()
            .size_full()
            .gap_3()
            .p_3()
            .bg(theme.background)
            .text_color(theme.foreground)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .gap_3()
                    .min_w(px(0.))
                    .overflow_hidden()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_3()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_3()
                                    .child(Label::new("Fireface UCX II"))
                                    .child(
                                        Label::new(self.status.clone())
                                            .text_color(theme.muted_foreground),
                                    ),
                            )
                            .child(
                                Checkbox::new("theme-dark")
                                    .small()
                                    .label("Dark")
                                    .checked(self.config.dark)
                                    .disabled(!self.controls_ready)
                                    .on_change(cx.listener(|this, checked: &bool, window, cx| {
                                        if !this.controls_ready {
                                            return;
                                        }
                                        this.config.dark = *checked;
                                        apply_theme(this.config.dark, window, cx);
                                        this.flush_config();
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(Label::new("Submix"))
                            .child(
                                div().w(scaled_px(SUBMIX_WIDTH, scale)).child(
                                    Select::new(&self.submix)
                                        .small()
                                        .disabled(!self.controls_ready)
                                        .menu_width(scaled_px(SUBMIX_WIDTH, scale)),
                                ),
                            ),
                    )
                    .child(self.row_view("Input", RowKind::Input, theme.muted_foreground))
                    .child(self.row_view("Playback", RowKind::Playback, theme.muted_foreground))
                    .child(self.row_view("Output", RowKind::Output, theme.muted_foreground)),
            )
            .child(self.globals.clone())
    }
}

/// Channel and dynamics meters run only while the mixer is shown.
fn meter_demand_for(hidden: bool, dynamics_open: bool, connected: bool) -> MeterDemand {
    let meters = !hidden;
    MeterDemand {
        channel_meters: meters,
        dynamics_meters: meters && dynamics_open,
        autolevel_meters: meters && dynamics_open,
        // Status refresh starts after the opening dump, once the mixer is open.
        durec_status: connected,
    }
}

fn saved_port_matches_ids(a: &DeviceId, b: &DeviceId) -> bool {
    a.hw_name == b.hw_name || (a.serial.is_some() && a.serial == b.serial)
}

fn playback_snapshot_blank(snap: &UcxiiState) -> bool {
    (0..20).all(|out| {
        (0..20).all(|pb| {
            let db = snap.mix_send(out, rme_ucxii::MixSource::Playback(pb)).db;
            db.is_infinite() && db.is_sign_negative()
        })
    })
}

fn apply_theme(dark: bool, window: &mut Window, cx: &mut App) {
    let mode = if dark {
        ThemeMode::Dark
    } else {
        ThemeMode::Light
    };
    Theme::change(mode, Some(window), cx);
}

impl MixerApp {
    fn row_view(
        &self,
        title: &'static str,
        row: RowKind,
        muted: gpui_kit::Hsla,
    ) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap_1()
            .w_full()
            .min_w(px(0.))
            .overflow_hidden()
            .child(Label::new(title).text_color(muted))
            .child(
                div()
                    .id(title)
                    .flex()
                    .gap_2()
                    .w_full()
                    .min_w(px(0.))
                    .overflow_hidden()
                    .children(self.row_strips(row)),
            )
    }

    fn cached_strip_scale(
        &mut self,
        viewport: gpui_kit::Size<Pixels>,
        scale: f32,
        cx: &App,
    ) -> f32 {
        let viewport_key = (f32::from(viewport.width), f32::from(viewport.height));
        let layout: Vec<_> = self
            .strips
            .iter()
            .map(|item| item.strip.read(cx).layout_key(cx))
            .collect();
        if let Some(cache) = &self.strip_scale_cache {
            if cache.viewport == viewport_key
                && (cache.window_scale - scale).abs() <= f32::EPSILON
                && cache.layout == layout
            {
                return cache.strip_scale;
            }
        }
        let strip_scale = self.strip_scale(viewport, scale, cx);
        self.strip_scale_cache = Some(StripScaleCache {
            viewport: viewport_key,
            window_scale: scale,
            layout,
            strip_scale,
        });
        strip_scale
    }

    fn strip_scale(&self, viewport: gpui_kit::Size<Pixels>, scale: f32, cx: &App) -> f32 {
        let available = strip_column_width(
            f32::from(viewport.width),
            scale,
            f32::from(PANEL_WIDTH),
            f32::from(SCROLLBAR_GUTTER),
        );
        let mut fitted = scale;
        for row in [RowKind::Input, RowKind::Playback, RowKind::Output] {
            let (strips, gaps) = self.row_parts(row, cx);
            // Row gaps follow the window rem, not the strip scale.
            let room = (available - gaps * scale).max(1.0);
            fitted = fitted.min(fit_scale(scale, strips * scale, room));
        }
        fitted
    }

    fn row_parts(&self, row: RowKind, cx: &App) -> (f32, f32) {
        let mut strips = 0.0;
        let mut count = 0usize;
        for item in self.strips.iter().filter(|item| item.row == row) {
            strips += item.strip.read(cx).layout_width(1.0, cx);
            count += 1;
        }
        let gaps = count.saturating_sub(1) as f32 * MIXER_ROW_GAP;
        (strips, gaps)
    }
}

fn restored_bounds(cx: &App) -> Bounds<Pixels> {
    let config = load_config();
    match (
        config.window_x,
        config.window_y,
        config.window_width,
        config.window_height,
    ) {
        (Some(x), Some(y), Some(width), Some(height)) if width > 0.0 && height > 0.0 => Bounds {
            origin: point(px(x), px(y)),
            size: size(px(width), px(height)),
        },
        _ => Bounds::centered(
            None,
            size(px(MIXER_DESIGN_WIDTH), px(MIXER_DESIGN_HEIGHT)),
            cx,
        ),
    }
}

/// Open the wired Fireface UCX II mixer window.
pub fn run() {
    application().with_assets(assets::Assets).run(|cx| {
        init(cx);
        let bounds = restored_bounds(cx);
        open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("rme-mixer".into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            cx,
            |window, cx| cx.new(|cx| MixerApp::new(window, cx)),
        )
        .detach_and_log_err(cx);
    });
}

#[cfg(test)]
mod tests {
    use super::meter_demand_for;

    #[test]
    fn hidden_mixer_pauses_channel_and_dynamics_meters() {
        let shown = meter_demand_for(false, true, true);
        assert!(shown.channel_meters);
        assert!(shown.dynamics_meters);
        assert!(shown.autolevel_meters);
        assert!(shown.durec_status);

        let hidden = meter_demand_for(true, true, true);
        assert!(!hidden.channel_meters);
        assert!(!hidden.dynamics_meters);
        assert!(!hidden.autolevel_meters);
        assert!(hidden.durec_status);

        let opening = meter_demand_for(false, false, false);
        assert!(!opening.durec_status);
    }
}

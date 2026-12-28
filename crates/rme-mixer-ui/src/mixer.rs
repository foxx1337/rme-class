//! Wired UCX II mixer window. Uses the approved strip and pop-out controls.

use std::time::{Duration, Instant};

use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::label::Label;
use gpui_kit::component::select::{SearchableVec, Select, SelectEvent, SelectState};
use gpui_kit::component::{ActiveTheme, IndexPath, Sizable as _, Theme, ThemeMode};
use gpui_kit::*;
use rme_ucxii::{MeterDemand, UcxiiState};

use crate::bind::{
    apply_writes_locally, capture_routing, category_for, live_from_snapshot, pair_names,
    record_mix_writes, submix_labels, submix_output_index, submix_slot_for_output, writes_for_edit,
    RowKind, WriteOp,
};
use crate::config::{load as load_config, save as save_config, MixerConfig};
use crate::host::{HostEvent, SessionHost};
use crate::live::StripLive;
use crate::scale::{scaled_px, window_scale, BASE_REM_PX, MIXER_DESIGN_HEIGHT, MIXER_DESIGN_WIDTH};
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

pub struct MixerApp {
    strips: Vec<RowStrip>,
    submix: Entity<SelectState<SearchableVec<&'static str>>>,
    config: MixerConfig,
    snapshot: Option<UcxiiState>,
    status: SharedString,
    host: SessionHost,
    applying: bool,
    pending_apply: bool,
    persist_dirty: bool,
    routing_input: bool,
    routing_playback: bool,
    pending_window_bounds: Option<(f32, f32, f32, f32)>,
    window_bounds_changed_at: Option<Instant>,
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
                let stereo = match row {
                    RowKind::Input => config.input_stereo[pair],
                    RowKind::Playback => config.playback_stereo[pair],
                    RowKind::Output => config.output_stereo[pair],
                };
                let category = category_for(row, pair);
                let id = format!("{row:?}-{pair}");
                let strip = cx.new(|cx| {
                    ChannelStrip::new(id, category, left, right, stereo, 0.0, 0.0, window, cx)
                });
                strips.push(RowStrip {
                    row,
                    pair,
                    strip,
                    last: StripLive {
                        stereo,
                        ..StripLive::default()
                    },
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

        let mut subscriptions = vec![submix_observe];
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
        let host = SessionHost::start(config.clone());
        host.set_meter_demand(MeterDemand {
            channel_meters: true,
            ..Default::default()
        });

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
            config,
            snapshot: None,
            status: "Looking for Fireface UCX II…".into(),
            host,
            applying: false,
            pending_apply: false,
            persist_dirty: false,
            routing_input,
            routing_playback,
            pending_window_bounds: None,
            window_bounds_changed_at: None,
            _subscriptions: subscriptions,
            _poll: poll,
        }
    }

    fn drain_host(&mut self, cx: &mut Context<Self>) {
        for event in self.host.poll() {
            match event {
                HostEvent::Status(status) => {
                    self.status = status.into();
                }
                HostEvent::Snapshot(snap) => {
                    if !self.any_fader_dragging(cx) {
                        self.remember_routing(&snap);
                    }
                    self.snapshot = Some(*snap);
                    self.pending_apply = true;
                }
            }
        }
        self.settle_window_bounds();
        if !self.any_fader_dragging(cx) {
            if let Some(snap) = self.snapshot.clone() {
                self.remember_routing(&snap);
            }
        }
        if self.persist_dirty && !self.any_fader_dragging(cx) {
            self.flush_config();
        }
        cx.notify();
    }

    fn apply_snapshot(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(snap) = self.snapshot.clone() else {
            self.pending_apply = false;
            return;
        };
        self.applying = true;
        let submix = self.config.submix.min(19) as usize;
        let submix_stereo = snap.mix.output_stereo[submix] || snap.outputs[submix].stereo;
        for row in &mut self.strips {
            if matches!(row.row, RowKind::Input | RowKind::Playback) {
                row.strip.update(cx, |strip, cx| {
                    strip.set_submix_stereo(submix_stereo, cx);
                });
            }
            let mut live = live_from_snapshot(row.row, row.pair, &snap, &self.config);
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
        self.applying = false;
        self.pending_apply = false;
        self.refresh_meter_demand(cx);
    }

    fn on_strip_event(&mut self, index: usize, event: &ChannelStripEvent, cx: &mut Context<Self>) {
        if self.applying {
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

    fn refresh_meter_demand(&self, cx: &App) {
        let dynamics = self
            .strips
            .iter()
            .any(|row| row.strip.read(cx).dynamics_open());
        self.host.set_meter_demand(MeterDemand {
            channel_meters: true,
            dynamics_meters: dynamics,
            autolevel_meters: dynamics,
            durec_status: false,
        });
    }

    fn any_fader_dragging(&self, cx: &App) -> bool {
        self.strips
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

    fn settle_window_bounds(&mut self) {
        let Some(changed_at) = self.window_bounds_changed_at else {
            return;
        };
        if changed_at.elapsed() < Duration::from_millis(250) {
            return;
        }
        let Some((x, y, width, height)) = self.pending_window_bounds else {
            return;
        };
        self.window_bounds_changed_at = None;
        self.pending_window_bounds = None;
        if self.config.window_x == Some(x)
            && self.config.window_y == Some(y)
            && self.config.window_width == Some(width)
            && self.config.window_height == Some(height)
        {
            return;
        }
        self.config.window_x = Some(x);
        self.config.window_y = Some(y);
        self.config.window_width = Some(width);
        self.config.window_height = Some(height);
        self.persist_dirty = true;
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
        let scale = window_scale(
            window.viewport_size(),
            MIXER_DESIGN_WIDTH,
            MIXER_DESIGN_HEIGHT,
        );
        window.set_rem_size(px(BASE_REM_PX * scale));
        for row in &self.strips {
            row.strip
                .update(cx, |strip, cx| strip.set_ui_scale(scale, cx));
        }
        let theme = cx.theme();
        self.remember_window_bounds(window);
        div()
            .flex()
            .flex_col()
            .size_full()
            .gap_3()
            .p_3()
            .bg(theme.background)
            .text_color(theme.foreground)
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
                                Label::new(self.status.clone()).text_color(theme.muted_foreground),
                            ),
                    )
                    .child(
                        Checkbox::new("theme-dark")
                            .small()
                            .label("Dark")
                            .checked(self.config.dark)
                            .on_change(cx.listener(|this, checked: &bool, window, cx| {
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
                                .menu_width(scaled_px(SUBMIX_WIDTH, scale)),
                        ),
                    ),
            )
            .child(self.row_view("Input", RowKind::Input, theme.muted_foreground))
            .child(self.row_view("Playback", RowKind::Playback, theme.muted_foreground))
            .child(self.row_view("Output", RowKind::Output, theme.muted_foreground))
    }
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
            .child(Label::new(title).text_color(muted))
            .child(
                div()
                    .id(title)
                    .flex()
                    .gap_2()
                    .overflow_x_scroll()
                    .children(self.row_strips(row)),
            )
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

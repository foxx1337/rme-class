//! Room EQ pop-out for one UCX II output strip.

use gpui_kit::component::button::Button;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::select::{SearchableVec, Select, SelectEvent, SelectItem, SelectState};
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState, SliderValue};
use gpui_kit::component::{ActiveTheme, IndexPath, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::bind::{
    clamp_room_eq_channel, room_eq_band_has_type, room_eq_delay_ms, room_eq_delay_s_from_ms,
    RoomEqChannelLive, ROOMEQ_BAND1_TYPES, ROOMEQ_BAND89_TYPES, ROOMEQ_DELAY_MAX_MS,
    ROOMEQ_DELAY_STEP_MS,
};
use crate::db::VolumeScale;
use crate::eq::plot_freq_labels;
use crate::fader::{VolumeFader, VolumeFaderEvent};
use crate::room_eq_preset::{apply_preset_text, format_preset_text};
use crate::scale::scaled_px;

const BOX_WIDTH: Pixels = px(60.);
const DELAY_SLIDER_WIDTH: Pixels = px(220.);
const DELAY_BOX_WIDTH: Pixels = px(60.);
const BOX_GAP: Pixels = px(6.);
const TYPE_MENU_WIDTH: Pixels = px(120.);
const TYPE_WIDTH: Pixels = px(44.);
const LABEL_WIDTH: Pixels = px(36.);
const BAND_WIDTH: Pixels = px(68.);
const PLOT_HEIGHT: Pixels = px(72.);
const GAIN_FADER_HEIGHT: Pixels = px(56.);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FilterType {
    Peak,
    LowShelf,
    HighShelf,
    LowPass,
    HighPass,
}

#[derive(Clone, Copy)]
struct PlotBand {
    kind: FilterType,
    freq: f32,
    gain_db: f32,
    q: f32,
}

impl PlotBand {
    fn magnitude_power(self, f2: f64) -> f64 {
        let f4 = f2 * f2;
        let f2f = f64::from(self.freq) * f64::from(self.freq);
        let f4f = f2f * f2f;
        let a = 10f64.powf(f64::from(self.gain_db) / 40.0);
        let q = 1.0 / (f64::from(self.q) * f64::from(self.q));
        let (a0, a1, a2, b0, b1) = match self.kind {
            FilterType::Peak => (
                f4f,
                (q * a * a - 2.0) * f2f,
                1.0,
                f4f,
                (q / (a * a) - 2.0) * f2f,
            ),
            FilterType::LowPass => (f4f, 0.0, 0.0, f4f, (q - 2.0) * f2f),
            FilterType::HighPass => (0.0, 0.0, 1.0, f4f, (q - 2.0) * f2f),
            FilterType::LowShelf => (
                a * a * f4f,
                a * (q - 2.0) * f2f,
                1.0,
                f4f / (a * a),
                (q - 2.0) / a * f2f,
            ),
            FilterType::HighShelf => (
                a * a * f4f,
                a * a * a * (q - 2.0) * f2f,
                a * a * a * a,
                a * a * f4f,
                a * (q - 2.0) * f2f,
            ),
        };
        (a0 + a1 * f2 + a2 * f4) / (b0 + b1 * f2 + f4)
    }
}

#[derive(Clone, Copy)]
struct ParamSpec {
    min: f32,
    max: f32,
    step: f32,
    decimals: usize,
}

const FREQ: ParamSpec = ParamSpec {
    min: 20.0,
    max: 20000.0,
    step: 1.0,
    decimals: 0,
};
const Q: ParamSpec = ParamSpec {
    min: 0.4,
    max: 9.9,
    step: 0.1,
    decimals: 1,
};
const DELAY: ParamSpec = ParamSpec {
    min: 0.0,
    max: ROOMEQ_DELAY_MAX_MS,
    step: ROOMEQ_DELAY_STEP_MS,
    decimals: 2,
};

#[derive(Clone)]
struct TypeChoice {
    index: usize,
    name: &'static str,
    short: &'static str,
}

impl SelectItem for TypeChoice {
    type Value = usize;

    fn title(&self) -> SharedString {
        self.name.into()
    }

    fn display_title(&self) -> Option<AnyElement> {
        Some(div().child(self.short).into_any_element())
    }

    fn value(&self) -> &Self::Value {
        &self.index
    }
}

struct BoxControl {
    spec: ParamSpec,
    value: f32,
    input: Entity<InputState>,
}

struct DelayControl {
    spec: ParamSpec,
    value: f32,
    slider: Entity<SliderState>,
    input: Entity<InputState>,
    dragging: bool,
}

#[derive(Clone, Debug)]
pub enum RoomEqEvent {
    Edited,
}

/// Room EQ editor shown in an output strip pop-out.
pub struct RoomEqPanel {
    id: SharedString,
    live: RoomEqChannelLive,
    band1_type: Entity<SelectState<SearchableVec<TypeChoice>>>,
    band8_type: Entity<SelectState<SearchableVec<TypeChoice>>>,
    band9_type: Entity<SelectState<SearchableVec<TypeChoice>>>,
    gains: [Entity<VolumeFader>; 9],
    freqs: [BoxControl; 9],
    qs: [BoxControl; 9],
    delay: DelayControl,
    applying: bool,
    ui_scale: f32,
    load_error: Option<SharedString>,
    _load_task: Option<Task<()>>,
    _save_task: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<RoomEqEvent> for RoomEqPanel {}

impl RoomEqPanel {
    pub fn new(id: impl Into<SharedString>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let id = id.into();
        let live = RoomEqChannelLive::default();
        let band1_type = select_types(ROOMEQ_BAND1_TYPES, window, cx);
        let band8_type = select_types(ROOMEQ_BAND89_TYPES, window, cx);
        let band9_type = select_types(ROOMEQ_BAND89_TYPES, window, cx);
        let gains = std::array::from_fn(|band| {
            cx.new(|cx| {
                VolumeFader::new(format!("{id}-g{}", band + 1), "", 0.0, window, cx)
                    .scale(gain_scale())
                    .height(GAIN_FADER_HEIGHT)
                    .input_width(BOX_WIDTH)
                    .box_below()
                    .marks(&[0.0])
                    .disabled(true)
            })
        });
        let freqs = std::array::from_fn(|_| make_box(FREQ, window, cx));
        let qs = std::array::from_fn(|_| make_box(Q, window, cx));
        let delay = make_delay(window, cx);

        let mut subscriptions: Vec<Subscription> = gains
            .iter()
            .enumerate()
            .map(|(band, gain)| {
                cx.subscribe(gain, move |this, _, event: &VolumeFaderEvent, cx| {
                    if !this.live.enabled {
                        return;
                    }
                    let (VolumeFaderEvent::Change(db) | VolumeFaderEvent::Release(db)) = event;
                    this.live.bands[band].gain_db = *db;
                    this.live = clamp_room_eq_channel(this.live.clone());
                    if !this.applying {
                        cx.emit(RoomEqEvent::Edited);
                    }
                    cx.notify();
                })
            })
            .collect();
        subscribe_type(cx, &band1_type, 0, &mut subscriptions);
        subscribe_type(cx, &band8_type, 7, &mut subscriptions);
        subscribe_type(cx, &band9_type, 8, &mut subscriptions);
        subscribe_delay(&delay, window, cx, &mut subscriptions);
        for band in 0..9 {
            subscribe_box(&freqs[band], band, true, window, cx, &mut subscriptions);
            subscribe_box(&qs[band], band, false, window, cx, &mut subscriptions);
        }

        let mut panel = Self {
            id,
            live,
            band1_type,
            band8_type,
            band9_type,
            gains,
            freqs,
            qs,
            delay,
            applying: false,
            ui_scale: 1.0,
            load_error: None,
            _load_task: None,
            _save_task: None,
            _subscriptions: subscriptions,
        };
        panel.apply_channel(window, cx);
        panel
    }

    pub fn values(&self) -> RoomEqChannelLive {
        self.live.clone()
    }

    pub fn set_ui_scale(&mut self, scale: f32, cx: &mut Context<Self>) {
        if (self.ui_scale - scale).abs() > f32::EPSILON {
            self.ui_scale = scale;
            for gain in &self.gains {
                gain.update(cx, |fader, cx| fader.set_ui_scale(scale, cx));
            }
            cx.notify();
        }
    }

    pub fn slider_dragging(&self, cx: &App) -> bool {
        self.delay.dragging || self.gains.iter().any(|gain| gain.read(cx).is_dragging())
    }

    pub fn keep_dragged(
        &self,
        live: &mut RoomEqChannelLive,
        current: &RoomEqChannelLive,
        cx: &App,
    ) {
        if self.delay.dragging {
            live.delay_s = current.delay_s;
        }
        for band in 0..9 {
            if self.gains[band].read(cx).is_dragging() {
                live.bands[band].gain_db = current.bands[band].gain_db;
            }
        }
    }

    pub fn apply(&mut self, live: RoomEqChannelLive, window: &mut Window, cx: &mut Context<Self>) {
        self.live = clamp_room_eq_channel(live);
        self.applying = true;
        self.apply_channel(window, cx);
        self.applying = false;
        cx.notify();
    }

    fn open_preset_browser(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Load equalizer preset".into()),
        });
        self._load_task = Some(cx.spawn_in(window, async move |this, cx| {
            let picked = rx.await;
            let path = match picked {
                Ok(Ok(Some(paths))) => paths.into_iter().next(),
                _ => None,
            };
            let Some(path) = path else {
                return;
            };
            let text = match std::fs::read_to_string(&path) {
                Ok(text) => text,
                Err(err) => {
                    let _ = this.update_in(cx, |panel, _, cx| {
                        panel.load_error = Some(format!("Could not read preset: {err}").into());
                        cx.notify();
                    });
                    return;
                }
            };
            let _ = this.update_in(cx, |panel, window, cx| {
                panel.load_preset_text(&text, window, cx);
            });
        }));
    }

    fn load_preset_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        match apply_preset_text(text, &self.live) {
            Ok(live) => {
                self.load_error = None;
                self.live = live;
                self.applying = true;
                self.apply_channel(window, cx);
                self.applying = false;
                cx.emit(RoomEqEvent::Edited);
                cx.notify();
            }
            Err(err) => {
                self.load_error = Some(err.into());
                cx.notify();
            }
        }
    }

    fn open_preset_save_browser(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let directory = std::env::var_os("HOME")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from("."));
        let rx = cx.prompt_for_new_path(&directory, Some("RoomEQ ParametricEQ.txt"));
        let text = format_preset_text(&self.live);
        self._save_task = Some(cx.spawn_in(window, async move |this, cx| {
            let picked = rx.await;
            let path = match picked {
                Ok(Ok(Some(path))) => path,
                _ => return,
            };
            let write = std::fs::write(&path, text);
            let _ = this.update_in(cx, |panel, _, cx| {
                panel.load_error = write
                    .err()
                    .map(|err| format!("Could not save preset: {err}").into());
                cx.notify();
            });
        }));
    }

    fn apply_channel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let channel = self.live.clone();
        set_type(&self.band1_type, channel.bands[0].kind, window, cx);
        set_type(&self.band8_type, channel.bands[7].kind, window, cx);
        set_type(&self.band9_type, channel.bands[8].kind, window, cx);
        for band in 0..9 {
            self.gains[band].update(cx, |fader, cx| {
                fader.set_disabled(!channel.enabled, cx);
                fader.set_value_db(channel.bands[band].gain_db, window, cx);
            });
            self.freqs[band].value = f32::from(channel.bands[band].freq);
            write_box(&self.freqs[band], window, cx);
            self.qs[band].value = channel.bands[band].q;
            write_box(&self.qs[band], window, cx);
        }
        self.set_delay(room_eq_delay_ms(channel.delay_s), window, cx, false);
    }

    fn on_delay_slider(
        &mut self,
        event: &SliderEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            SliderEvent::Change(value) => {
                self.delay.dragging = true;
                self.set_delay(slider_f32(*value), window, cx, true);
            }
            SliderEvent::Release(value) => {
                self.delay.dragging = false;
                self.set_delay(slider_f32(*value), window, cx, true);
            }
        }
    }

    fn on_delay_input(&mut self, event: &InputEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            InputEvent::Change | InputEvent::PressEnter { .. } | InputEvent::Blur => {
                let text = self.delay.input.read(cx).value();
                if let Some(value) = parse_param(self.delay.spec, text.as_ref()) {
                    self.set_delay(value, window, cx, true);
                }
                if !matches!(event, InputEvent::Change) {
                    write_delay_box(&self.delay, window, cx);
                }
            }
            _ => {}
        }
    }

    fn on_box_input(
        &mut self,
        band: usize,
        freq: bool,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.live.enabled {
            return;
        }
        match event {
            InputEvent::Change | InputEvent::PressEnter { .. } | InputEvent::Blur => {
                let text = self.box_control(band, freq).input.read(cx).value();
                if let Some(value) = parse_param(self.box_control(band, freq).spec, text.as_ref()) {
                    self.set_box(band, freq, value, window, cx, true);
                }
                if !matches!(event, InputEvent::Change) {
                    write_box(self.box_control(band, freq), window, cx);
                }
            }
            _ => {}
        }
    }

    fn on_wheel(
        &mut self,
        target: WheelTarget,
        event: &ScrollEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if target != WheelTarget::Delay && !self.live.enabled {
            return;
        }
        let delta = event.delta.pixel_delta(px(20.));
        let axis = if delta.y != px(0.) { delta.y } else { delta.x };
        if axis == px(0.) {
            return;
        }
        let spec = match target {
            WheelTarget::Delay => self.delay.spec,
            WheelTarget::Freq(band) => self.freqs[band].spec,
            WheelTarget::Q(band) => self.qs[band].spec,
        };
        let steps = if event.modifiers.shift { 10.0 } else { 1.0 };
        let signed = if axis > px(0.) { steps } else { -steps };
        match target {
            WheelTarget::Delay => {
                let next = self.delay.value + signed * spec.step;
                self.set_delay(next, window, cx, true);
                write_delay_box(&self.delay, window, cx);
            }
            WheelTarget::Freq(band) => {
                let next = self.freqs[band].value + signed * spec.step;
                self.set_box(band, true, next, window, cx, true);
                write_box(&self.freqs[band], window, cx);
            }
            WheelTarget::Q(band) => {
                let next = self.qs[band].value + signed * spec.step;
                self.set_box(band, false, next, window, cx, true);
                write_box(&self.qs[band], window, cx);
            }
        }
        cx.stop_propagation();
    }

    fn set_delay(&mut self, value: f32, window: &mut Window, cx: &mut Context<Self>, emit: bool) {
        let value = clamp_param(self.delay.spec, value);
        self.delay.value = value;
        self.delay
            .slider
            .update(cx, |slider, cx| slider.set_value(value, window, cx));
        self.live.delay_s = room_eq_delay_s_from_ms(value);
        self.live = clamp_room_eq_channel(self.live.clone());
        self.delay.value = room_eq_delay_ms(self.live.delay_s);
        self.delay.slider.update(cx, |slider, cx| {
            slider.set_value(self.delay.value, window, cx)
        });
        if !self
            .delay
            .input
            .read(cx)
            .focus_handle(cx)
            .is_focused(window)
        {
            write_delay_box(&self.delay, window, cx);
        }
        if emit && !self.applying {
            cx.emit(RoomEqEvent::Edited);
        }
        cx.notify();
    }

    fn set_box(
        &mut self,
        band: usize,
        freq: bool,
        value: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
        emit: bool,
    ) {
        let spec = self.box_control(band, freq).spec;
        let value = clamp_param(spec, value);
        self.box_control_mut(band, freq).value = value;
        if freq {
            self.live.bands[band].freq = value.round() as i16;
        } else {
            self.live.bands[band].q = value;
        }
        self.live = clamp_room_eq_channel(self.live.clone());
        if freq {
            self.freqs[band].value = f32::from(self.live.bands[band].freq);
        } else {
            self.qs[band].value = self.live.bands[band].q;
        }
        if !self
            .box_control(band, freq)
            .input
            .read(cx)
            .focus_handle(cx)
            .is_focused(window)
        {
            write_box(self.box_control(band, freq), window, cx);
        }
        if emit && !self.applying {
            cx.emit(RoomEqEvent::Edited);
        }
        cx.notify();
    }

    fn box_control(&self, band: usize, freq: bool) -> &BoxControl {
        if freq {
            &self.freqs[band]
        } else {
            &self.qs[band]
        }
    }

    fn box_control_mut(&mut self, band: usize, freq: bool) -> &mut BoxControl {
        if freq {
            &mut self.freqs[band]
        } else {
            &mut self.qs[band]
        }
    }

    fn plot_bands(&self) -> [PlotBand; 9] {
        std::array::from_fn(|band| PlotBand {
            kind: room_eq_filter_type(band, self.live.bands[band].kind),
            freq: f32::from(self.live.bands[band].freq),
            gain_db: self.live.bands[band].gain_db,
            q: self.live.bands[band].q,
        })
    }

    fn type_name(&self, band: usize) -> &'static str {
        let kind = self.live.bands[band].kind.max(0) as usize;
        let labels = if band == 0 {
            ROOMEQ_BAND1_TYPES
        } else {
            ROOMEQ_BAND89_TYPES
        };
        labels[kind.min(3)]
    }
}

impl Render for RoomEqPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let scale = self.ui_scale;
        let id = self.id.clone();
        let enabled = self.live.enabled;
        let bands = self.plot_bands();
        let grid = theme.border;
        let curve = theme.blue;
        let plot_bg = theme.muted;

        let mut types = band_row("Type", &theme, scale);
        let mut gains = band_row("Gain", &theme, scale);
        let mut freqs = band_row("Freq", &theme, scale);
        let mut qs = band_row("Q", &theme, scale);
        for band in 0..9 {
            types = types.child(
                div()
                    .w(scaled_px(BAND_WIDTH, scale))
                    .flex()
                    .justify_center()
                    .when(room_eq_band_has_type(band), |this| {
                        let select = match band {
                            0 => &self.band1_type,
                            7 => &self.band8_type,
                            _ => &self.band9_type,
                        };
                        let full = self.type_name(band);
                        this.child(
                            div()
                                .id(SharedString::from(format!("{id}-type-{band}")))
                                .w(scaled_px(TYPE_WIDTH, scale))
                                .tooltip(move |window, cx| {
                                    gpui_kit::component::tooltip::Tooltip::new(full)
                                        .build(window, cx)
                                })
                                .child(
                                    Select::new(select)
                                        .small()
                                        .w_full()
                                        .menu_width(scaled_px(TYPE_MENU_WIDTH, scale)),
                                ),
                        )
                    }),
            );
            gains = gains.child(
                div()
                    .w(scaled_px(BAND_WIDTH, scale))
                    .flex()
                    .justify_center()
                    .child(self.gains[band].clone()),
            );
            freqs = freqs.child(box_cell(
                &self.freqs[band],
                WheelTarget::Freq(band),
                enabled,
                scale,
                cx,
            ));
            qs = qs.child(box_cell(
                &self.qs[band],
                WheelTarget::Q(band),
                enabled,
                scale,
                cx,
            ));
        }

        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        Checkbox::new(SharedString::from(format!("{id}-enabled")))
                            .small()
                            .label("Room EQ")
                            .checked(enabled)
                            .on_change(cx.listener(|this, on: &bool, _, cx| {
                                if this.applying {
                                    return;
                                }
                                this.live.enabled = *on;
                                for gain in &this.gains {
                                    gain.update(cx, |fader, cx| {
                                        fader.set_disabled(!this.live.enabled, cx)
                                    });
                                }
                                cx.emit(RoomEqEvent::Edited);
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new(SharedString::from(format!("{id}-load-preset")))
                            .small()
                            .label("Load preset")
                            .tooltip("Load an AutoEq ParametricEQ preset")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_preset_browser(window, cx);
                            })),
                    )
                    .child(
                        Button::new(SharedString::from(format!("{id}-save-preset")))
                            .small()
                            .label("Save preset")
                            .tooltip("Save the 9 Room EQ bands as ParametricEQ text")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_preset_save_browser(window, cx);
                            })),
                    ),
            )
            .when_some(self.load_error.clone(), |this, error| {
                this.child(div().text_xs().text_color(theme.danger).child(error))
            })
            .child(
                canvas(
                    |_, _, _| {},
                    move |bounds, _, window, _| {
                        let width = f32::from(bounds.size.width).max(1.0);
                        let height = f32::from(bounds.size.height).max(1.0);
                        window.paint_quad(fill(bounds, plot_bg));
                        for i in 0..5 {
                            let y = bounds.origin.y + px(height * (4.0 + i as f32 * 10.0) / 48.0);
                            window.paint_quad(fill(
                                Bounds {
                                    origin: point(bounds.origin.x, y),
                                    size: size(bounds.size.width, px(1.)),
                                },
                                grid,
                            ));
                        }
                        for i in 0..3 {
                            let x = bounds.origin.x + px((7.0 + 10.0 * i as f32) * width / 30.0);
                            window.paint_quad(fill(
                                Bounds {
                                    origin: point(x, bounds.origin.y),
                                    size: size(px(1.), bounds.size.height),
                                },
                                grid,
                            ));
                        }
                        let mut path = PathBuilder::stroke(px(2.));
                        for x in 0..width as i32 {
                            let db = curve_db(&bands, x as f32, width);
                            let y = height / 2.0 + db * height / 48.0;
                            let point =
                                point(bounds.origin.x + px(x as f32), bounds.origin.y + px(y));
                            if x == 0 {
                                path.move_to(point);
                            } else {
                                path.line_to(point);
                            }
                        }
                        if let Ok(path) = path.build() {
                            window.with_content_mask(Some(ContentMask { bounds }), |window| {
                                window.paint_path(path, curve);
                            });
                        }
                    },
                )
                .w_full()
                .h(scaled_px(PLOT_HEIGHT, scale))
                .flex_none(),
            )
            .child(plot_freq_labels(theme.muted_foreground))
            .child(types)
            .child(gains)
            .child(freqs)
            .child(qs)
            .child(delay_row(&self.delay, &theme, scale, cx))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WheelTarget {
    Delay,
    Freq(usize),
    Q(usize),
}

fn gain_scale() -> VolumeScale {
    VolumeScale {
        min_db: -20.0,
        max_db: 20.0,
        step_db: 0.1,
        neg_inf_db: -100.0,
    }
}

fn curve_db(bands: &[PlotBand; 9], x: f32, width: f32) -> f32 {
    let f2 = 10f64.powf(2.0 * (f64::from(x) * 3.0 / f64::from(width) + 1.3));
    let mut y = 1.0;
    for band in bands {
        y *= band.magnitude_power(f2);
    }
    (-10.0 * y.max(1e-12).log10()) as f32
}

fn room_eq_filter_type(band: usize, index: i16) -> FilterType {
    let index = index.max(0) as usize;
    match band {
        0 => match index {
            1 => FilterType::LowShelf,
            2 => FilterType::HighPass,
            3 => FilterType::LowPass,
            _ => FilterType::Peak,
        },
        7 | 8 => match index {
            1 => FilterType::HighShelf,
            2 => FilterType::LowPass,
            3 => FilterType::HighPass,
            _ => FilterType::Peak,
        },
        _ => FilterType::Peak,
    }
}

pub(crate) fn room_eq_type_short(name: &str) -> &'static str {
    match name {
        "Peak" => "Pk",
        "Low Shelf" => "LS",
        "High Shelf" => "HS",
        "High Pass" => "HP",
        "Low Pass" => "LP",
        _ => "Pk",
    }
}

fn band_row(label: &'static str, theme: &gpui_kit::component::Theme, scale: f32) -> Div {
    div().flex().gap_1().items_center().child(
        div()
            .w(scaled_px(LABEL_WIDTH, scale))
            .text_xs()
            .text_color(theme.muted_foreground)
            .child(label),
    )
}

fn box_cell(
    control: &BoxControl,
    target: WheelTarget,
    enabled: bool,
    scale: f32,
    cx: &mut Context<RoomEqPanel>,
) -> impl IntoElement {
    div()
        .id(SharedString::from(format!("roomeq-box-{target:?}")))
        .w(scaled_px(BAND_WIDTH, scale))
        .flex()
        .justify_center()
        .on_scroll(cx.listener(move |this, event, window, cx| {
            this.on_wheel(target, event, window, cx);
        }))
        .child(
            div()
                .w(scaled_px(BOX_WIDTH, scale))
                .child(Input::new(&control.input).small().disabled(!enabled)),
        )
}

fn delay_row(
    delay: &DelayControl,
    theme: &gpui_kit::component::Theme,
    scale: f32,
    cx: &mut Context<RoomEqPanel>,
) -> impl IntoElement {
    div()
        .id("roomeq-delay-row")
        .flex()
        .items_center()
        .gap_1()
        .on_scroll(cx.listener(|this, event, window, cx| {
            this.on_wheel(WheelTarget::Delay, event, window, cx);
        }))
        .child(
            div()
                .w(scaled_px(LABEL_WIDTH, scale))
                .text_xs()
                .text_color(theme.muted_foreground)
                .child("Delay"),
        )
        .child(
            div()
                .w(scaled_px(DELAY_SLIDER_WIDTH, scale))
                .child(Slider::new(&delay.slider).w(scaled_px(DELAY_SLIDER_WIDTH, scale))),
        )
        .child(
            div()
                .w(scaled_px(DELAY_BOX_WIDTH, scale))
                .ml(scaled_px(BOX_GAP, scale))
                .child(Input::new(&delay.input).small()),
        )
        .child(
            div()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child("ms"),
        )
}

fn make_box(spec: ParamSpec, window: &mut Window, cx: &mut Context<RoomEqPanel>) -> BoxControl {
    let value = clamp_param(spec, spec.min);
    let input = cx.new(|cx| InputState::new(window, cx).default_value(format_param(spec, value)));
    BoxControl { spec, value, input }
}

fn make_delay(window: &mut Window, cx: &mut Context<RoomEqPanel>) -> DelayControl {
    let value = clamp_param(DELAY, DELAY.min);
    let slider = cx.new(|_| {
        SliderState::new()
            .min(DELAY.min)
            .max(DELAY.max)
            .step(DELAY.step)
            .default_value(value)
    });
    let input = cx.new(|cx| InputState::new(window, cx).default_value(format_param(DELAY, value)));
    DelayControl {
        spec: DELAY,
        value,
        slider,
        input,
        dragging: false,
    }
}

fn subscribe_delay(
    delay: &DelayControl,
    window: &mut Window,
    cx: &mut Context<RoomEqPanel>,
    subscriptions: &mut Vec<Subscription>,
) {
    subscriptions.push(cx.subscribe_in(
        &delay.slider,
        window,
        |this, _, event: &SliderEvent, window, cx| {
            this.on_delay_slider(event, window, cx);
        },
    ));
    subscriptions.push(cx.subscribe_in(
        &delay.input,
        window,
        |this, _, event: &InputEvent, window, cx| {
            this.on_delay_input(event, window, cx);
        },
    ));
}

fn subscribe_box(
    control: &BoxControl,
    band: usize,
    freq: bool,
    window: &mut Window,
    cx: &mut Context<RoomEqPanel>,
    subscriptions: &mut Vec<Subscription>,
) {
    subscriptions.push(cx.subscribe_in(
        &control.input,
        window,
        move |this, _, event: &InputEvent, window, cx| {
            this.on_box_input(band, freq, event, window, cx);
        },
    ));
}

fn subscribe_type(
    cx: &mut Context<RoomEqPanel>,
    select: &Entity<SelectState<SearchableVec<TypeChoice>>>,
    band: usize,
    subscriptions: &mut Vec<Subscription>,
) {
    subscriptions.push(cx.subscribe(select, move |this, _, event, cx| {
        if this.applying || !this.live.enabled {
            return;
        }
        let SelectEvent::Confirm(value) = event;
        if let Some(index) = value {
            this.live.bands[band].kind = *index as i16;
            cx.emit(RoomEqEvent::Edited);
            cx.notify();
        }
    }));
}

fn select_types(
    labels: &'static [&'static str],
    window: &mut Window,
    cx: &mut Context<RoomEqPanel>,
) -> Entity<SelectState<SearchableVec<TypeChoice>>> {
    let items = labels
        .iter()
        .enumerate()
        .map(|(index, name)| TypeChoice {
            index,
            name,
            short: room_eq_type_short(name),
        })
        .collect::<Vec<_>>();
    cx.new(|cx| {
        SelectState::new(
            SearchableVec::new(items),
            Some(IndexPath::new(0)),
            window,
            cx,
        )
    })
}

fn set_type(
    select: &Entity<SelectState<SearchableVec<TypeChoice>>>,
    value: i16,
    window: &mut Window,
    cx: &mut Context<RoomEqPanel>,
) {
    select.update(cx, |select, cx| {
        select.set_selected_index(Some(IndexPath::new(value.max(0) as usize)), window, cx);
    });
}

fn write_box(control: &BoxControl, window: &mut Window, cx: &mut Context<RoomEqPanel>) {
    let text = format_param(control.spec, control.value);
    if control.input.read(cx).value().as_ref() != text {
        control
            .input
            .update(cx, |input, cx| input.set_value(text, window, cx));
    }
}

fn write_delay_box(delay: &DelayControl, window: &mut Window, cx: &mut Context<RoomEqPanel>) {
    let text = format_param(delay.spec, delay.value);
    if delay.input.read(cx).value().as_ref() != text {
        delay
            .input
            .update(cx, |input, cx| input.set_value(text, window, cx));
    }
}

fn clamp_param(spec: ParamSpec, value: f32) -> f32 {
    let stepped = if spec.step > 0.0 {
        (value / spec.step).round() * spec.step
    } else {
        value
    };
    stepped.clamp(spec.min, spec.max)
}

fn format_param(spec: ParamSpec, value: f32) -> String {
    format!("{:.*}", spec.decimals, clamp_param(spec, value))
}

fn parse_param(spec: ParamSpec, text: &str) -> Option<f32> {
    text.trim()
        .trim_end_matches("ms")
        .trim()
        .parse::<f32>()
        .ok()
        .map(|value| clamp_param(spec, value))
}

fn slider_f32(value: SliderValue) -> f32 {
    match value {
        SliderValue::Single(value) => value,
        SliderValue::Range(start, _) => start,
    }
}

#[cfg(test)]
mod tests {
    use super::room_eq_type_short;

    #[test]
    fn type_short_labels_are_one_or_two_letters() {
        for name in ["Peak", "Low Shelf", "High Shelf", "High Pass", "Low Pass"] {
            let short = room_eq_type_short(name);
            assert!((1..=2).contains(&short.len()), "{name} -> {short}");
        }
        assert_eq!(room_eq_type_short("Peak"), "Pk");
        assert_eq!(room_eq_type_short("Low Shelf"), "LS");
        assert_eq!(room_eq_type_short("High Shelf"), "HS");
        assert_eq!(room_eq_type_short("High Pass"), "HP");
        assert_eq!(room_eq_type_short("Low Pass"), "LP");
    }
}

//! Room EQ pop-out for one UCX II output strip.

use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::select::{SearchableVec, Select, SelectEvent, SelectState};
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState, SliderValue};
use gpui_kit::component::{ActiveTheme, IndexPath, Sizable as _};
use gpui_kit::*;

use crate::bind::{
    clamp_room_eq_channel, room_eq_band_has_type, room_eq_delay_ms, room_eq_delay_s_from_ms,
    RoomEqChannelLive, ROOMEQ_BAND1_TYPES, ROOMEQ_BAND89_TYPES, ROOMEQ_DELAY_MAX_MS,
    ROOMEQ_DELAY_STEP_MS,
};
use crate::scale::scaled_px;

const BOX_WIDTH: Pixels = px(60.);
const SLIDER_WIDTH: Pixels = px(120.);
const BOX_GAP: Pixels = px(6.);
const DROPDOWN_WIDTH: Pixels = px(148.);
const LABEL_WIDTH: Pixels = px(52.);
const PLOT_HEIGHT: Pixels = px(72.);
const PARAMS_PER_BAND: usize = 3;
const DELAY_INDEX: usize = 27;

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

const GAIN: ParamSpec = ParamSpec {
    min: -20.0,
    max: 20.0,
    step: 0.1,
    decimals: 1,
};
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

struct ParamControl {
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
    band1_type: Entity<SelectState<SearchableVec<&'static str>>>,
    band8_type: Entity<SelectState<SearchableVec<&'static str>>>,
    band9_type: Entity<SelectState<SearchableVec<&'static str>>>,
    delay: ParamControl,
    bands: [ParamControl; 27],
    applying: bool,
    ui_scale: f32,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<RoomEqEvent> for RoomEqPanel {}

impl RoomEqPanel {
    pub fn new(id: impl Into<SharedString>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let live = RoomEqChannelLive::default();
        let band1_type = select_static(ROOMEQ_BAND1_TYPES, window, cx);
        let band8_type = select_static(ROOMEQ_BAND89_TYPES, window, cx);
        let band9_type = select_static(ROOMEQ_BAND89_TYPES, window, cx);
        let delay = make_param(DELAY, window, cx);
        let bands = std::array::from_fn(|index| {
            let spec = match index % PARAMS_PER_BAND {
                0 => GAIN,
                1 => FREQ,
                _ => Q,
            };
            make_param(spec, window, cx)
        });

        let mut subscriptions = Vec::new();
        subscribe_type(cx, &band1_type, 0, ROOMEQ_BAND1_TYPES, &mut subscriptions);
        subscribe_type(cx, &band8_type, 7, ROOMEQ_BAND89_TYPES, &mut subscriptions);
        subscribe_type(cx, &band9_type, 8, ROOMEQ_BAND89_TYPES, &mut subscriptions);
        subscribe_param(&delay, DELAY_INDEX, window, cx, &mut subscriptions);
        for index in 0..27 {
            subscribe_param(&bands[index], index, window, cx, &mut subscriptions);
        }

        let mut panel = Self {
            id: id.into(),
            live,
            band1_type,
            band8_type,
            band9_type,
            delay,
            bands,
            applying: false,
            ui_scale: 1.0,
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
            cx.notify();
        }
    }

    pub fn slider_dragging(&self) -> bool {
        self.delay.dragging || self.bands.iter().any(|param| param.dragging)
    }

    pub fn keep_dragged(&self, live: &mut RoomEqChannelLive, current: &RoomEqChannelLive) {
        if self.delay.dragging {
            live.delay_s = current.delay_s;
        }
        for band in 0..9 {
            if self.bands[band * 3].dragging {
                live.bands[band].gain_db = current.bands[band].gain_db;
            }
            if self.bands[band * 3 + 1].dragging {
                live.bands[band].freq = current.bands[band].freq;
            }
            if self.bands[band * 3 + 2].dragging {
                live.bands[band].q = current.bands[band].q;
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

    fn apply_channel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let channel = self.live.clone();
        set_type(&self.band1_type, channel.bands[0].kind, window, cx);
        set_type(&self.band8_type, channel.bands[7].kind, window, cx);
        set_type(&self.band9_type, channel.bands[8].kind, window, cx);
        self.set_param(
            DELAY_INDEX,
            room_eq_delay_ms(channel.delay_s),
            window,
            cx,
            false,
        );
        for band in 0..9 {
            self.set_param(band * 3, channel.bands[band].gain_db, window, cx, false);
            self.set_param(
                band * 3 + 1,
                channel.bands[band].freq as f32,
                window,
                cx,
                false,
            );
            self.set_param(band * 3 + 2, channel.bands[band].q, window, cx, false);
        }
    }

    fn on_slider(
        &mut self,
        index: usize,
        event: &SliderEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if index != DELAY_INDEX && !self.live.enabled {
            return;
        }
        match event {
            SliderEvent::Change(value) => {
                self.param_mut(index).dragging = true;
                self.set_param(index, slider_f32(*value), window, cx, true);
            }
            SliderEvent::Release(value) => {
                self.param_mut(index).dragging = false;
                self.set_param(index, slider_f32(*value), window, cx, true);
            }
        }
    }

    fn on_input(
        &mut self,
        index: usize,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if index != DELAY_INDEX && !self.live.enabled {
            return;
        }
        match event {
            InputEvent::Change | InputEvent::PressEnter { .. } | InputEvent::Blur => {
                let text = self.param(index).input.read(cx).value();
                if let Some(value) = parse_param(self.param(index).spec, text.as_ref()) {
                    self.set_param(index, value, window, cx, true);
                }
                if !matches!(event, InputEvent::Change) {
                    self.write_param(index, window, cx);
                }
            }
            _ => {}
        }
    }

    fn on_wheel(
        &mut self,
        index: usize,
        event: &ScrollEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if index != DELAY_INDEX && !self.live.enabled {
            return;
        }
        let delta = event.delta.pixel_delta(px(20.));
        let axis = if delta.y != px(0.) { delta.y } else { delta.x };
        if axis == px(0.) {
            return;
        }
        let spec = self.param(index).spec;
        let steps = if event.modifiers.shift { 10.0 } else { 1.0 };
        let signed = if axis > px(0.) { steps } else { -steps };
        let next = self.param(index).value + signed * spec.step;
        self.set_param(index, next, window, cx, true);
        self.write_param(index, window, cx);
        cx.stop_propagation();
    }

    fn set_param(
        &mut self,
        index: usize,
        value: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
        emit: bool,
    ) {
        let spec = self.param(index).spec;
        let value = clamp_param(spec, value);
        {
            let param = self.param_mut(index);
            param.value = value;
            param
                .slider
                .update(cx, |slider, cx| slider.set_value(value, window, cx));
        }
        self.store_param(index, value);
        if index == DELAY_INDEX {
            let snapped = self.delay.value;
            self.delay
                .slider
                .update(cx, |slider, cx| slider.set_value(snapped, window, cx));
        }
        if !self
            .param(index)
            .input
            .read(cx)
            .focus_handle(cx)
            .is_focused(window)
        {
            self.write_param(index, window, cx);
        }
        if emit && !self.applying {
            cx.emit(RoomEqEvent::Edited);
        }
        cx.notify();
    }

    fn store_param(&mut self, index: usize, value: f32) {
        if index == DELAY_INDEX {
            self.live.delay_s = room_eq_delay_s_from_ms(value);
        } else {
            let band = index / PARAMS_PER_BAND;
            match index % PARAMS_PER_BAND {
                0 => self.live.bands[band].gain_db = value,
                1 => self.live.bands[band].freq = value.round() as i16,
                _ => self.live.bands[band].q = value,
            }
        }
        self.live = clamp_room_eq_channel(self.live.clone());
        if index == DELAY_INDEX {
            self.delay.value = room_eq_delay_ms(self.live.delay_s);
        }
    }

    fn write_param(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let param = self.param(index);
        let text = format_param(param.spec, param.value);
        if param.input.read(cx).value().as_ref() != text {
            param
                .input
                .update(cx, |input, cx| input.set_value(text, window, cx));
        }
    }

    fn param(&self, index: usize) -> &ParamControl {
        if index == DELAY_INDEX {
            &self.delay
        } else {
            &self.bands[index]
        }
    }

    fn param_mut(&mut self, index: usize) -> &mut ParamControl {
        if index == DELAY_INDEX {
            &mut self.delay
        } else {
            &mut self.bands[index]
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
        let mut body = div()
            .flex()
            .flex_col()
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
                        cx.emit(RoomEqEvent::Edited);
                        cx.notify();
                    })),
            )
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
                .h(scaled_px(PLOT_HEIGHT, scale)),
            )
            .child(
                div()
                    .flex()
                    .justify_between()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child("100")
                    .child("1k")
                    .child("10k"),
            );
        for band in 0..9 {
            body = body.child(
                gpui_kit::component::label::Label::new(format!("Band {}", band + 1))
                    .text_color(theme.muted_foreground),
            );
            if room_eq_band_has_type(band) {
                let select = match band {
                    0 => &self.band1_type,
                    7 => &self.band8_type,
                    _ => &self.band9_type,
                };
                body = body.child(
                    Select::new(select)
                        .small()
                        .menu_width(scaled_px(DROPDOWN_WIDTH, scale)),
                );
            }
            body = body
                .child(param_row(
                    "Gain dB",
                    &self.bands[band * 3],
                    band * 3,
                    enabled,
                    &theme,
                    scale,
                    cx,
                ))
                .child(param_row(
                    "Freq",
                    &self.bands[band * 3 + 1],
                    band * 3 + 1,
                    enabled,
                    &theme,
                    scale,
                    cx,
                ))
                .child(param_row(
                    "Q",
                    &self.bands[band * 3 + 2],
                    band * 3 + 2,
                    enabled,
                    &theme,
                    scale,
                    cx,
                ));
        }
        body.child(param_row(
            "Delay ms",
            &self.delay,
            DELAY_INDEX,
            true,
            &theme,
            scale,
            cx,
        ))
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

fn param_row(
    label: &'static str,
    param: &ParamControl,
    index: usize,
    enabled: bool,
    theme: &gpui_kit::component::Theme,
    scale: f32,
    cx: &mut Context<RoomEqPanel>,
) -> impl IntoElement {
    div()
        .id(SharedString::from(format!("roomeq-{index}-row")))
        .flex()
        .items_center()
        .gap_1()
        .on_scroll(cx.listener(move |this, event, window, cx| {
            this.on_wheel(index, event, window, cx);
        }))
        .child(
            div()
                .w(scaled_px(LABEL_WIDTH, scale))
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(label),
        )
        .child(
            div().w(scaled_px(SLIDER_WIDTH, scale)).child(
                Slider::new(&param.slider)
                    .w(scaled_px(SLIDER_WIDTH, scale))
                    .disabled(!enabled),
            ),
        )
        .child(
            div()
                .w(scaled_px(BOX_WIDTH, scale))
                .ml(scaled_px(BOX_GAP, scale))
                .child(Input::new(&param.input).small().disabled(!enabled)),
        )
}

fn make_param(spec: ParamSpec, window: &mut Window, cx: &mut Context<RoomEqPanel>) -> ParamControl {
    let value = clamp_param(spec, spec.min);
    let slider = cx.new(|_| {
        SliderState::new()
            .min(spec.min)
            .max(spec.max)
            .step(spec.step)
            .default_value(value)
    });
    let input = cx.new(|cx| InputState::new(window, cx).default_value(format_param(spec, value)));
    ParamControl {
        spec,
        value,
        slider,
        input,
        dragging: false,
    }
}

fn subscribe_param(
    param: &ParamControl,
    index: usize,
    window: &mut Window,
    cx: &mut Context<RoomEqPanel>,
    subscriptions: &mut Vec<Subscription>,
) {
    subscriptions.push(cx.subscribe_in(
        &param.slider,
        window,
        move |this, _, event: &SliderEvent, window, cx| {
            this.on_slider(index, event, window, cx);
        },
    ));
    subscriptions.push(cx.subscribe_in(
        &param.input,
        window,
        move |this, _, event: &InputEvent, window, cx| {
            this.on_input(index, event, window, cx);
        },
    ));
}

fn subscribe_type(
    cx: &mut Context<RoomEqPanel>,
    select: &Entity<SelectState<SearchableVec<&'static str>>>,
    band: usize,
    labels: &'static [&'static str],
    subscriptions: &mut Vec<Subscription>,
) {
    subscriptions.push(cx.subscribe(select, move |this, _, event, cx| {
        if this.applying || !this.live.enabled {
            return;
        }
        let SelectEvent::Confirm(value) = event;
        if let Some(name) = value {
            if let Some(index) = labels.iter().position(|label| label == name) {
                this.live.bands[band].kind = index as i16;
                cx.emit(RoomEqEvent::Edited);
                cx.notify();
            }
        }
    }));
}

fn select_static(
    labels: &'static [&'static str],
    window: &mut Window,
    cx: &mut Context<RoomEqPanel>,
) -> Entity<SelectState<SearchableVec<&'static str>>> {
    cx.new(|cx| {
        SelectState::new(
            SearchableVec::new(labels.to_vec()),
            Some(IndexPath::new(0)),
            window,
            cx,
        )
    })
}

fn set_type(
    select: &Entity<SelectState<SearchableVec<&'static str>>>,
    value: i16,
    window: &mut Window,
    cx: &mut Context<RoomEqPanel>,
) {
    select.update(cx, |select, cx| {
        select.set_selected_index(Some(IndexPath::new(value.max(0) as usize)), window, cx);
    });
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

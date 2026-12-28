//! Room EQ controls for the right-hand mixer panel.

use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::select::{SearchableVec, Select, SelectEvent, SelectState};
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState, SliderValue};
use gpui_kit::component::{ActiveTheme, IndexPath, Sizable as _};
use gpui_kit::*;

use crate::bind::{
    clamp_room_eq_channel, room_eq_band_has_type, room_eq_output_labels, RoomEqLive,
    ROOMEQ_BAND1_TYPES, ROOMEQ_BAND89_TYPES,
};
use crate::scale::scaled_px;

const BOX_WIDTH: Pixels = px(60.);
const SLIDER_WIDTH: Pixels = px(80.);
const BOX_GAP: Pixels = px(6.);
const DROPDOWN_WIDTH: Pixels = px(148.);
const PARAMS_PER_BAND: usize = 3;
const DELAY_INDEX: usize = 27;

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
    max: 0.425,
    step: 0.001,
    decimals: 3,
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

/// Room EQ editor shown under Control Room in the right-hand panel.
pub struct RoomEqPanel {
    live: RoomEqLive,
    output: usize,
    output_select: Entity<SelectState<SearchableVec<String>>>,
    output_labels: Vec<String>,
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
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let live = RoomEqLive::default();
        let labels = room_eq_output_labels(None);
        let output_select = cx.new(|cx| {
            SelectState::new(
                SearchableVec::new(labels.clone()),
                Some(IndexPath::new(0)),
                window,
                cx,
            )
        });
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
        subscriptions.push(cx.subscribe_in(
            &output_select,
            window,
            |this, _, event, window, cx| {
                if this.applying {
                    return;
                }
                let SelectEvent::Confirm(value) = event;
                if let Some(name) = value {
                    if let Some(index) = this.output_labels.iter().position(|label| label == name) {
                        this.output = index;
                        this.applying = true;
                        this.apply_channel(window, cx);
                        this.applying = false;
                        cx.notify();
                    }
                }
            },
        ));
        subscribe_type(cx, &band1_type, 0, ROOMEQ_BAND1_TYPES, &mut subscriptions);
        subscribe_type(cx, &band8_type, 7, ROOMEQ_BAND89_TYPES, &mut subscriptions);
        subscribe_type(cx, &band9_type, 8, ROOMEQ_BAND89_TYPES, &mut subscriptions);
        subscribe_param(&delay, DELAY_INDEX, window, cx, &mut subscriptions);
        for index in 0..27 {
            subscribe_param(&bands[index], index, window, cx, &mut subscriptions);
        }

        let mut panel = Self {
            live,
            output: 0,
            output_select,
            output_labels: labels,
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

    pub fn live(&self) -> RoomEqLive {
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

    pub fn keep_dragged(&self, live: &mut RoomEqLive, current: &RoomEqLive) {
        let out = self.output;
        if self.delay.dragging {
            live.outputs[out].delay_s = current.outputs[out].delay_s;
        }
        for band in 0..9 {
            if self.bands[band * 3].dragging {
                live.outputs[out].bands[band].gain_db = current.outputs[out].bands[band].gain_db;
            }
            if self.bands[band * 3 + 1].dragging {
                live.outputs[out].bands[band].freq = current.outputs[out].bands[band].freq;
            }
            if self.bands[band * 3 + 2].dragging {
                live.outputs[out].bands[band].q = current.outputs[out].bands[band].q;
            }
        }
    }

    pub fn set_output_labels(
        &mut self,
        labels: Vec<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if labels == self.output_labels {
            return;
        }
        self.output_labels = labels.clone();
        self.applying = true;
        self.output_select.update(cx, |select, cx| {
            select.set_items(SearchableVec::new(labels), window, cx);
            select.set_selected_index(Some(IndexPath::new(self.output)), window, cx);
        });
        self.applying = false;
        cx.notify();
    }

    pub fn apply_live(&mut self, live: &RoomEqLive, window: &mut Window, cx: &mut Context<Self>) {
        self.live = live.clone();
        for channel in &mut self.live.outputs {
            *channel = clamp_room_eq_channel(channel.clone());
        }
        self.applying = true;
        self.apply_channel(window, cx);
        self.applying = false;
        cx.notify();
    }

    pub fn body(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let scale = self.ui_scale;
        let channel = self.live.outputs[self.output].clone();
        let enabled = channel.enabled;
        let mut body = div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(Label::new("Output"))
                    .child(
                        Select::new(&self.output_select)
                            .small()
                            .menu_width(scaled_px(DROPDOWN_WIDTH, scale)),
                    ),
            )
            .child(
                Checkbox::new("roomeq-enabled")
                    .small()
                    .label("Enabled")
                    .checked(enabled)
                    .on_change(cx.listener(|this, on: &bool, _, cx| {
                        if this.applying {
                            return;
                        }
                        this.live.outputs[this.output].enabled = *on;
                        cx.emit(RoomEqEvent::Edited);
                        cx.notify();
                    })),
            )
            .child(param_row(
                "Delay s",
                &self.delay,
                DELAY_INDEX,
                true,
                &theme,
                scale,
                cx,
            ));
        for band in 0..9 {
            body = body
                .child(Label::new(format!("Band {}", band + 1)).text_color(theme.muted_foreground));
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
        body
    }

    fn apply_channel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let channel = self.live.outputs[self.output].clone();
        set_type(&self.band1_type, channel.bands[0].kind, window, cx);
        set_type(&self.band8_type, channel.bands[7].kind, window, cx);
        set_type(&self.band9_type, channel.bands[8].kind, window, cx);
        self.set_param(DELAY_INDEX, channel.delay_s, window, cx, false);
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
        if index != DELAY_INDEX && !self.live.outputs[self.output].enabled {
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
        if index != DELAY_INDEX && !self.live.outputs[self.output].enabled {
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
        if index != DELAY_INDEX && !self.live.outputs[self.output].enabled {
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
        let channel = &mut self.live.outputs[self.output];
        if index == DELAY_INDEX {
            channel.delay_s = value;
        } else {
            let band = index / PARAMS_PER_BAND;
            match index % PARAMS_PER_BAND {
                0 => channel.bands[band].gain_db = value,
                1 => channel.bands[band].freq = value.round() as i16,
                _ => channel.bands[band].q = value,
            }
        }
        self.live.outputs[self.output] = clamp_room_eq_channel(channel.clone());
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
}

impl Render for RoomEqPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.body(cx)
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
                .w(scaled_px(px(52.), scale))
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
        if this.applying || !this.live.outputs[this.output].enabled {
            return;
        }
        let SelectEvent::Confirm(value) = event;
        if let Some(name) = value {
            if let Some(index) = labels.iter().position(|label| label == name) {
                this.live.outputs[this.output].bands[band].kind = index as i16;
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

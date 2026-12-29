//! Control room controls for the right-hand mixer panel.

use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::select::{SearchableVec, Select, SelectEvent, SelectState};
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState, SliderValue};
use gpui_kit::component::{ActiveTheme, IndexPath, Sizable as _};
use gpui_kit::*;

use crate::bind::{
    clamp_control_room, main_out_index, main_out_labels, main_out_value, ControlRoomLive,
};
use crate::scale::scaled_px;

const BOX_WIDTH: Pixels = px(60.);
const SLIDER_WIDTH: Pixels = px(148.);
const BOX_GAP: Pixels = px(6.);
const DROPDOWN_WIDTH: Pixels = px(148.);

#[derive(Clone, Copy)]
struct ParamSpec {
    id: &'static str,
    label: &'static str,
    min: f32,
    max: f32,
    step: f32,
    decimals: usize,
}

const DIM_REDUCTION: ParamSpec = ParamSpec {
    id: "dim-reduction",
    label: "Dim Reduction",
    min: -65.0,
    max: 0.0,
    step: 0.1,
    decimals: 1,
};

const RECALL: ParamSpec = ParamSpec {
    id: "recall",
    label: "Recall",
    min: -65.0,
    max: 0.0,
    step: 0.1,
    decimals: 1,
};

struct ParamControl {
    spec: ParamSpec,
    value: f32,
    slider: Entity<SliderState>,
    input: Entity<InputState>,
    dragging: bool,
}

#[derive(Clone, Debug)]
pub enum ControlRoomEvent {
    Edited,
}

/// Control room editor shown under Echo in the right-hand panel.
pub struct ControlRoomPanel {
    live: ControlRoomLive,
    main_out: Entity<SelectState<SearchableVec<String>>>,
    main_out_labels: Vec<String>,
    dim_reduction: ParamControl,
    recall: ParamControl,
    applying: bool,
    ui_scale: f32,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<ControlRoomEvent> for ControlRoomPanel {}

impl ControlRoomPanel {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let live = ControlRoomLive::default();
        let labels = main_out_labels(None);
        let main_out = cx.new(|cx| {
            SelectState::new(
                SearchableVec::new(labels.clone()),
                Some(IndexPath::new(0)),
                window,
                cx,
            )
        });
        let dim_reduction = make_param(DIM_REDUCTION, window, cx);
        let recall = make_param(RECALL, window, cx);

        let mut subscriptions = Vec::new();
        subscriptions.push(cx.subscribe(&main_out, |this, _, event, cx| {
            if this.applying {
                return;
            }
            let SelectEvent::Confirm(value) = event;
            if let Some(name) = value {
                if let Some(index) = this.main_out_labels.iter().position(|label| label == name) {
                    this.live.main_out = main_out_value(index);
                    this.live = clamp_control_room(this.live.clone());
                    cx.emit(ControlRoomEvent::Edited);
                    cx.notify();
                }
            }
        }));
        subscribe_param(&dim_reduction, true, window, cx, &mut subscriptions);
        subscribe_param(&recall, false, window, cx, &mut subscriptions);

        let mut panel = Self {
            live,
            main_out,
            main_out_labels: labels,
            dim_reduction,
            recall,
            applying: false,
            ui_scale: 1.0,
            _subscriptions: subscriptions,
        };
        panel.apply_values(window, cx);
        panel
    }

    pub fn live(&self) -> ControlRoomLive {
        self.live.clone()
    }

    pub fn set_ui_scale(&mut self, scale: f32, cx: &mut Context<Self>) {
        if (self.ui_scale - scale).abs() > f32::EPSILON {
            self.ui_scale = scale;
            cx.notify();
        }
    }

    pub fn slider_dragging(&self) -> bool {
        self.dim_reduction.dragging || self.recall.dragging
    }

    pub fn keep_dragged(&self, live: &mut ControlRoomLive, current: &ControlRoomLive) {
        if self.dim_reduction.dragging {
            live.dim_reduction_db = current.dim_reduction_db;
        }
        if self.recall.dragging {
            live.recall_volume_db = current.recall_volume_db;
        }
    }

    pub fn main_out_labels(&self) -> Vec<String> {
        self.main_out_labels.clone()
    }

    pub fn set_main_out_labels(
        &mut self,
        labels: Vec<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if labels == self.main_out_labels {
            return;
        }
        self.main_out_labels = labels.clone();
        self.applying = true;
        self.main_out.update(cx, |select, cx| {
            select.set_items(SearchableVec::new(labels), window, cx);
            select.set_selected_index(
                Some(IndexPath::new(main_out_index(self.live.main_out))),
                window,
                cx,
            );
        });
        self.applying = false;
        cx.notify();
    }

    pub fn apply_live(
        &mut self,
        live: &ControlRoomLive,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.live = clamp_control_room(live.clone());
        self.applying = true;
        self.main_out.update(cx, |select, cx| {
            select.set_selected_index(
                Some(IndexPath::new(main_out_index(self.live.main_out))),
                window,
                cx,
            );
        });
        self.apply_values(window, cx);
        self.applying = false;
        cx.notify();
    }

    fn apply_values(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.set_param(true, self.live.dim_reduction_db, window, cx, false);
        self.set_param(false, self.live.recall_volume_db, window, cx, false);
    }

    fn toggle(&mut self, field: BoolField, on: bool, cx: &mut Context<Self>) {
        if self.applying {
            return;
        }
        match field {
            BoolField::MainMono => self.live.main_mono = on,
            BoolField::MuteEnable => self.live.mute_enable = on,
            BoolField::Dim => self.live.dim = on,
        }
        cx.emit(ControlRoomEvent::Edited);
        cx.notify();
    }

    fn on_slider(
        &mut self,
        dim_reduction: bool,
        event: &SliderEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            SliderEvent::Change(value) => {
                self.param_mut(dim_reduction).dragging = true;
                self.set_param(dim_reduction, slider_f32(*value), window, cx, true);
            }
            SliderEvent::Release(value) => {
                self.param_mut(dim_reduction).dragging = false;
                self.set_param(dim_reduction, slider_f32(*value), window, cx, true);
            }
        }
    }

    fn on_input(
        &mut self,
        dim_reduction: bool,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Change | InputEvent::PressEnter { .. } | InputEvent::Blur => {
                let text = self.param(dim_reduction).input.read(cx).value();
                if let Some(value) = parse_param(self.param(dim_reduction).spec, text.as_ref()) {
                    self.set_param(dim_reduction, value, window, cx, true);
                }
                if !matches!(event, InputEvent::Change) {
                    self.write_param(dim_reduction, window, cx);
                }
            }
            _ => {}
        }
    }

    fn on_wheel(
        &mut self,
        dim_reduction: bool,
        event: &ScrollEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let delta = event.delta.pixel_delta(px(20.));
        let axis = if delta.y != px(0.) { delta.y } else { delta.x };
        if axis == px(0.) {
            return;
        }
        let spec = self.param(dim_reduction).spec;
        let steps = if event.modifiers.shift { 10.0 } else { 1.0 };
        let signed = if axis > px(0.) { steps } else { -steps };
        let next = self.param(dim_reduction).value + signed * spec.step;
        self.set_param(dim_reduction, next, window, cx, true);
        // Wheel always rewrites the box, even while it has focus. Same as VolumeFader.
        self.write_param(dim_reduction, window, cx);
        cx.stop_propagation();
    }

    fn set_param(
        &mut self,
        dim_reduction: bool,
        value: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
        emit: bool,
    ) {
        let spec = self.param(dim_reduction).spec;
        let value = clamp_param(spec, value);
        {
            let param = self.param_mut(dim_reduction);
            param.value = value;
            param
                .slider
                .update(cx, |slider, cx| slider.set_value(value, window, cx));
        }
        if dim_reduction {
            self.live.dim_reduction_db = value;
        } else {
            self.live.recall_volume_db = value;
        }
        self.live = clamp_control_room(self.live.clone());
        if !self
            .param(dim_reduction)
            .input
            .read(cx)
            .focus_handle(cx)
            .is_focused(window)
        {
            self.write_param(dim_reduction, window, cx);
        }
        if emit && !self.applying {
            cx.emit(ControlRoomEvent::Edited);
        }
        cx.notify();
    }

    fn write_param(&mut self, dim_reduction: bool, window: &mut Window, cx: &mut Context<Self>) {
        let param = self.param(dim_reduction);
        let text = format_param(param.spec, param.value);
        if param.input.read(cx).value().as_ref() != text {
            param
                .input
                .update(cx, |input, cx| input.set_value(text, window, cx));
        }
    }

    fn param(&self, dim_reduction: bool) -> &ParamControl {
        if dim_reduction {
            &self.dim_reduction
        } else {
            &self.recall
        }
    }

    fn param_mut(&mut self, dim_reduction: bool) -> &mut ParamControl {
        if dim_reduction {
            &mut self.dim_reduction
        } else {
            &mut self.recall
        }
    }
}

#[derive(Clone, Copy)]
enum BoolField {
    MainMono,
    MuteEnable,
    Dim,
}

impl ControlRoomPanel {
    pub fn body(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let scale = self.ui_scale;
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(Label::new("Main Out"))
                    .child(
                        Select::new(&self.main_out)
                            .small()
                            .menu_width(scaled_px(DROPDOWN_WIDTH, scale)),
                    ),
            )
            .child(flag(
                "ctlroom-mono",
                "Mono",
                self.live.main_mono,
                BoolField::MainMono,
                cx,
            ))
            .child(flag(
                "ctlroom-mute-enable",
                "Mute Enable",
                self.live.mute_enable,
                BoolField::MuteEnable,
                cx,
            ))
            .child(param_row(&self.dim_reduction, true, &theme, scale, cx))
            .child(flag(
                "ctlroom-dim",
                "Dim",
                self.live.dim,
                BoolField::Dim,
                cx,
            ))
            .child(param_row(&self.recall, false, &theme, scale, cx))
    }
}

impl Render for ControlRoomPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let muted = cx.theme().muted_foreground;
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(Label::new("Control Room").text_color(muted))
            .child(self.body(cx))
    }
}

fn flag(
    id: &'static str,
    label: &'static str,
    checked: bool,
    field: BoolField,
    cx: &mut Context<ControlRoomPanel>,
) -> impl IntoElement {
    Checkbox::new(id)
        .small()
        .label(label)
        .checked(checked)
        .on_change(cx.listener(move |this, on: &bool, _, cx| {
            this.toggle(field, *on, cx);
        }))
}

fn param_row(
    param: &ParamControl,
    dim_reduction: bool,
    theme: &gpui_kit::component::Theme,
    scale: f32,
    cx: &mut Context<ControlRoomPanel>,
) -> impl IntoElement {
    let label = format!("{} dB", param.spec.label);
    div()
        .id(SharedString::from(format!("ctlroom-{}-row", param.spec.id)))
        .flex()
        .flex_col()
        .gap_1()
        .on_scroll(cx.listener(move |this, event, window, cx| {
            this.on_wheel(dim_reduction, event, window, cx);
        }))
        .child(
            div()
                .text_xs()
                .whitespace_nowrap()
                .text_color(theme.muted_foreground)
                .child(label),
        )
        .child(
            div()
                .flex()
                .items_center()
                .child(
                    div()
                        .w(scaled_px(SLIDER_WIDTH, scale))
                        .child(Slider::new(&param.slider).w(scaled_px(SLIDER_WIDTH, scale))),
                )
                .child(
                    div()
                        .w(scaled_px(BOX_WIDTH, scale))
                        .ml(scaled_px(BOX_GAP, scale))
                        .child(Input::new(&param.input).small()),
                ),
        )
}

fn make_param(
    spec: ParamSpec,
    window: &mut Window,
    cx: &mut Context<ControlRoomPanel>,
) -> ParamControl {
    let value = clamp_param(spec, spec.max);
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
    dim_reduction: bool,
    window: &mut Window,
    cx: &mut Context<ControlRoomPanel>,
    subscriptions: &mut Vec<Subscription>,
) {
    subscriptions.push(cx.subscribe_in(
        &param.slider,
        window,
        move |this, _, event: &SliderEvent, window, cx| {
            this.on_slider(dim_reduction, event, window, cx);
        },
    ));
    subscriptions.push(cx.subscribe_in(
        &param.input,
        window,
        move |this, _, event: &InputEvent, window, cx| {
            this.on_input(dim_reduction, event, window, cx);
        },
    ));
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
    let trimmed = text.trim();
    let numeric = trimmed
        .strip_suffix("dB")
        .or_else(|| trimmed.strip_suffix("db"))
        .map(str::trim)
        .unwrap_or(trimmed);
    numeric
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

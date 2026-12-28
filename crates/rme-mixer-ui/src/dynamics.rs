//! Dynamics and Auto Level pop-out for one UCX II strip. Fake local state only.

use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState, SliderValue};
use gpui_kit::component::ActiveTheme;
use gpui_kit::component::Sizable as _;
use gpui_kit::*;

use crate::live::DynamicsValues;
use crate::scale::scaled_px;

const BOX_WIDTH: Pixels = px(52.);
const SLIDER_WIDTH: Pixels = px(120.);
const LABEL_WIDTH: Pixels = px(88.);
const BOX_GAP: Pixels = px(8.);

#[derive(Clone, Copy)]
struct ParamSpec {
    id: &'static str,
    label: &'static str,
    min: f32,
    max: f32,
    step: f32,
    decimals: usize,
    unit_db: bool,
    default: f32,
    tooltip: Option<&'static str>,
}

const DYNAMICS_PARAMS: [ParamSpec; 7] = [
    ParamSpec {
        id: "gain",
        label: "Gain",
        min: -30.0,
        max: 30.0,
        step: 0.1,
        decimals: 1,
        unit_db: true,
        default: 0.0,
        tooltip: None,
    },
    ParamSpec {
        id: "attack",
        label: "Attack",
        min: 0.0,
        max: 200.0,
        step: 1.0,
        decimals: 0,
        unit_db: false,
        default: 0.0,
        tooltip: None,
    },
    ParamSpec {
        id: "release",
        label: "Release",
        min: 100.0,
        max: 999.0,
        step: 1.0,
        decimals: 0,
        unit_db: false,
        default: 100.0,
        tooltip: None,
    },
    ParamSpec {
        id: "comp-thres",
        label: "Comp. T.",
        min: -60.0,
        max: 0.0,
        step: 0.1,
        decimals: 1,
        unit_db: true,
        default: 0.0,
        tooltip: Some("Compression Threshold dB"),
    },
    ParamSpec {
        id: "comp-ratio",
        label: "Comp. Ratio",
        min: 1.0,
        max: 10.0,
        step: 0.1,
        decimals: 1,
        unit_db: false,
        default: 1.0,
        tooltip: None,
    },
    ParamSpec {
        id: "exp-thres",
        label: "Exp. Thres.",
        min: -99.0,
        max: 20.0,
        step: 0.1,
        decimals: 1,
        unit_db: true,
        default: 0.0,
        tooltip: None,
    },
    ParamSpec {
        id: "exp-ratio",
        label: "Exp. Ratio",
        min: 1.0,
        max: 10.0,
        step: 0.1,
        decimals: 1,
        unit_db: false,
        default: 1.0,
        tooltip: None,
    },
];

const AUTOLEVEL_PARAMS: [ParamSpec; 3] = [
    ParamSpec {
        id: "max-gain",
        label: "Max Gain",
        min: 0.0,
        max: 18.0,
        step: 0.1,
        decimals: 1,
        unit_db: true,
        default: 0.0,
        tooltip: None,
    },
    ParamSpec {
        id: "headroom",
        label: "Headroom",
        min: 3.0,
        max: 12.0,
        step: 0.1,
        decimals: 1,
        unit_db: true,
        default: 3.0,
        tooltip: None,
    },
    ParamSpec {
        id: "rise-time",
        label: "Rise Time",
        min: 0.1,
        max: 9.9,
        step: 0.1,
        decimals: 1,
        unit_db: false,
        default: 1.0,
        tooltip: None,
    },
];

struct ParamControl {
    spec: ParamSpec,
    value: f32,
    slider: Entity<SliderState>,
    input: Entity<InputState>,
    dragging: bool,
}

/// Local Dynamics editor shown in the strip D pop-out.
pub struct DynamicsPanel {
    id: SharedString,
    dynamics: bool,
    autolevel: bool,
    dynamics_params: [ParamControl; 7],
    autolevel_params: [ParamControl; 3],
    ui_scale: f32,
    _subscriptions: Vec<Subscription>,
}

impl DynamicsPanel {
    pub fn new(id: impl Into<SharedString>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let id = id.into();
        let mut subscriptions = Vec::new();

        let dynamics_params = DYNAMICS_PARAMS.map(|spec| make_param(spec, window, cx));
        let autolevel_params = AUTOLEVEL_PARAMS.map(|spec| make_param(spec, window, cx));

        for index in 0..7 {
            subscribe_param(
                &dynamics_params[index],
                index,
                true,
                window,
                cx,
                &mut subscriptions,
            );
        }
        for index in 0..3 {
            subscribe_param(
                &autolevel_params[index],
                index,
                false,
                window,
                cx,
                &mut subscriptions,
            );
        }

        Self {
            id,
            dynamics: false,
            autolevel: false,
            dynamics_params,
            autolevel_params,
            ui_scale: 1.0,
            _subscriptions: subscriptions,
        }
    }

    fn set_dynamics(&mut self, on: bool, cx: &mut Context<Self>) {
        self.dynamics = on;
        cx.notify();
    }

    pub fn values(&self) -> DynamicsValues {
        DynamicsValues {
            dynamics: self.dynamics,
            autolevel: self.autolevel,
            gain_db: self.dynamics_params[0].value,
            attack: self.dynamics_params[1].value,
            release: self.dynamics_params[2].value,
            comp_thres_db: self.dynamics_params[3].value,
            comp_ratio: self.dynamics_params[4].value,
            exp_thres_db: self.dynamics_params[5].value,
            exp_ratio: self.dynamics_params[6].value,
            max_gain_db: self.autolevel_params[0].value,
            headroom_db: self.autolevel_params[1].value,
            rise_time: self.autolevel_params[2].value,
        }
    }

    pub fn set_ui_scale(&mut self, scale: f32, cx: &mut Context<Self>) {
        if (self.ui_scale - scale).abs() <= f32::EPSILON {
            return;
        }
        self.ui_scale = scale;
        cx.notify();
    }

    pub fn slider_dragging(&self) -> bool {
        self.dynamics_params.iter().any(|param| param.dragging)
            || self.autolevel_params.iter().any(|param| param.dragging)
    }

    pub fn keep_dragged(
        &self,
        live: &mut crate::live::DynamicsValues,
        current: &crate::live::DynamicsValues,
    ) {
        if self.dynamics_params[0].dragging {
            live.gain_db = current.gain_db;
        }
        if self.dynamics_params[1].dragging {
            live.attack = current.attack;
        }
        if self.dynamics_params[2].dragging {
            live.release = current.release;
        }
        if self.dynamics_params[3].dragging {
            live.comp_thres_db = current.comp_thres_db;
        }
        if self.dynamics_params[4].dragging {
            live.comp_ratio = current.comp_ratio;
        }
        if self.dynamics_params[5].dragging {
            live.exp_thres_db = current.exp_thres_db;
        }
        if self.dynamics_params[6].dragging {
            live.exp_ratio = current.exp_ratio;
        }
        if self.autolevel_params[0].dragging {
            live.max_gain_db = current.max_gain_db;
        }
        if self.autolevel_params[1].dragging {
            live.headroom_db = current.headroom_db;
        }
        if self.autolevel_params[2].dragging {
            live.rise_time = current.rise_time;
        }
    }

    pub fn apply(&mut self, values: DynamicsValues, window: &mut Window, cx: &mut Context<Self>) {
        self.dynamics = values.dynamics;
        self.autolevel = values.autolevel;
        let dynamics = [
            values.gain_db,
            values.attack,
            values.release,
            values.comp_thres_db,
            values.comp_ratio,
            values.exp_thres_db,
            values.exp_ratio,
        ];
        let autolevel = [values.max_gain_db, values.headroom_db, values.rise_time];
        for (index, value) in dynamics.into_iter().enumerate() {
            self.set_param(true, index, value, window, cx);
        }
        for (index, value) in autolevel.into_iter().enumerate() {
            self.set_param(false, index, value, window, cx);
        }
        cx.notify();
    }

    fn on_slider(
        &mut self,
        dynamics_section: bool,
        index: usize,
        event: &SliderEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if dynamics_section && !self.dynamics || !dynamics_section && !self.autolevel {
            return;
        }
        match event {
            SliderEvent::Change(value) => {
                self.param_mut(dynamics_section, index).dragging = true;
                self.set_param(dynamics_section, index, slider_f32(*value), window, cx);
            }
            SliderEvent::Release(value) => {
                self.param_mut(dynamics_section, index).dragging = false;
                self.set_param(dynamics_section, index, slider_f32(*value), window, cx);
            }
        }
    }

    fn on_input(
        &mut self,
        dynamics_section: bool,
        index: usize,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if dynamics_section && !self.dynamics || !dynamics_section && !self.autolevel {
            return;
        }
        match event {
            InputEvent::Change | InputEvent::PressEnter { .. } | InputEvent::Blur => {
                let text = self.param(dynamics_section, index).input.read(cx).value();
                if let Some(value) =
                    parse_param(self.param(dynamics_section, index).spec, text.as_ref())
                {
                    self.set_param(dynamics_section, index, value, window, cx);
                }
                if !matches!(event, InputEvent::Change) {
                    self.write_param(dynamics_section, index, window, cx);
                }
            }
            _ => {}
        }
    }

    fn on_wheel(
        &mut self,
        dynamics_section: bool,
        index: usize,
        event: &ScrollEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if dynamics_section && !self.dynamics || !dynamics_section && !self.autolevel {
            return;
        }
        let delta = event.delta.pixel_delta(px(20.));
        let axis = if delta.y != px(0.) { delta.y } else { delta.x };
        if axis == px(0.) {
            return;
        }
        let spec = self.param(dynamics_section, index).spec;
        let steps = if event.modifiers.shift { 10.0 } else { 1.0 };
        let signed = if axis > px(0.) { steps } else { -steps };
        let next = self.param(dynamics_section, index).value + signed * spec.step;
        self.set_param(dynamics_section, index, next, window, cx);
        cx.stop_propagation();
    }

    fn set_param(
        &mut self,
        dynamics_section: bool,
        index: usize,
        value: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let spec = self.param(dynamics_section, index).spec;
        let value = clamp_param(spec, value);
        {
            let param = self.param_mut(dynamics_section, index);
            param.value = value;
            param
                .slider
                .update(cx, |slider, cx| slider.set_value(value, window, cx));
        }
        if !self
            .param(dynamics_section, index)
            .input
            .read(cx)
            .focus_handle(cx)
            .is_focused(window)
        {
            self.write_param(dynamics_section, index, window, cx);
        }
        cx.notify();
    }

    fn write_param(
        &mut self,
        dynamics_section: bool,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let param = self.param(dynamics_section, index);
        let text = format_param(param.spec, param.value);
        if param.input.read(cx).value().as_ref() != text {
            param
                .input
                .update(cx, |input, cx| input.set_value(text, window, cx));
        }
    }

    fn param(&self, dynamics_section: bool, index: usize) -> &ParamControl {
        if dynamics_section {
            &self.dynamics_params[index]
        } else {
            &self.autolevel_params[index]
        }
    }

    fn param_mut(&mut self, dynamics_section: bool, index: usize) -> &mut ParamControl {
        if dynamics_section {
            &mut self.dynamics_params[index]
        } else {
            &mut self.autolevel_params[index]
        }
    }
}

fn make_param(
    spec: ParamSpec,
    window: &mut Window,
    cx: &mut Context<DynamicsPanel>,
) -> ParamControl {
    let value = clamp_param(spec, spec.default);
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
    dynamics_section: bool,
    window: &mut Window,
    cx: &mut Context<DynamicsPanel>,
    subscriptions: &mut Vec<Subscription>,
) {
    subscriptions.push(cx.subscribe_in(
        &param.slider,
        window,
        move |this, _, event: &SliderEvent, window, cx| {
            this.on_slider(dynamics_section, index, event, window, cx);
        },
    ));
    subscriptions.push(cx.subscribe_in(
        &param.input,
        window,
        move |this, _, event: &InputEvent, window, cx| {
            this.on_input(dynamics_section, index, event, window, cx);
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
    let numeric = if spec.unit_db {
        trimmed
            .strip_suffix("dB")
            .or_else(|| trimmed.strip_suffix("db"))
            .map(str::trim)
            .unwrap_or(trimmed)
    } else {
        trimmed
    };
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

fn param_row(
    panel_id: &SharedString,
    param: &ParamControl,
    dynamics_section: bool,
    index: usize,
    enabled: bool,
    theme: &gpui_kit::component::Theme,
    scale: f32,
    cx: &mut Context<DynamicsPanel>,
) -> impl IntoElement {
    let label = if param.spec.unit_db {
        format!("{} dB", param.spec.label)
    } else {
        param.spec.label.to_string()
    };
    div()
        .id(SharedString::from(format!(
            "{panel_id}-{}-row",
            param.spec.id
        )))
        .flex()
        .items_center()
        .gap_1()
        .on_scroll(cx.listener(move |this, event, window, cx| {
            this.on_wheel(dynamics_section, index, event, window, cx);
        }))
        .child({
            let mut label_el = div()
                .id(SharedString::from(format!(
                    "{panel_id}-{}-label",
                    param.spec.id
                )))
                .w(scaled_px(LABEL_WIDTH, scale))
                .text_xs()
                .whitespace_nowrap()
                .text_color(theme.muted_foreground)
                .child(label);
            if let Some(tooltip) = param.spec.tooltip {
                label_el = label_el.tooltip(move |window, cx| {
                    gpui_kit::component::tooltip::Tooltip::new(tooltip).build(window, cx)
                });
            }
            label_el
        })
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

impl Render for DynamicsPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let id = self.id.clone();
        let scale = self.ui_scale;
        let dynamics_on = self.dynamics;
        let autolevel_on = self.autolevel;

        let mut body = div().flex().flex_col().gap_1().child(
            Checkbox::new(SharedString::from(format!("{id}-dynamics")))
                .small()
                .label("Dynamics")
                .checked(self.dynamics)
                .on_change(cx.listener(|this, checked, _, cx| {
                    this.set_dynamics(*checked, cx);
                })),
        );

        for index in 0..7 {
            body = body.child(param_row(
                &id,
                &self.dynamics_params[index],
                true,
                index,
                dynamics_on,
                &theme,
                scale,
                cx,
            ));
        }

        body = body.child(
            Checkbox::new(SharedString::from(format!("{id}-autolevel")))
                .small()
                .label("Auto Level")
                .checked(self.autolevel)
                .on_change(cx.listener(|this, checked, _, cx| {
                    this.autolevel = *checked;
                    cx.notify();
                })),
        );
        for index in 0..3 {
            body = body.child(param_row(
                &id,
                &self.autolevel_params[index],
                false,
                index,
                autolevel_on,
                &theme,
                scale,
                cx,
            ));
        }

        body
    }
}

#[cfg(test)]
mod tests {
    use super::{clamp_param, format_param, parse_param, AUTOLEVEL_PARAMS, DYNAMICS_PARAMS};

    #[test]
    fn dynamics_ranges_clamp_and_step() {
        let gain = DYNAMICS_PARAMS[0];
        assert!((clamp_param(gain, -40.0) + 30.0).abs() < 1e-5);
        assert!((clamp_param(gain, 40.0) - 30.0).abs() < 1e-5);
        assert_eq!(format_param(gain, -12.34), "-12.3");

        let attack = DYNAMICS_PARAMS[1];
        assert_eq!(clamp_param(attack, -4.0), 0.0);
        assert_eq!(clamp_param(attack, 200.4), 200.0);
        assert_eq!(clamp_param(attack, 10.6), 11.0);

        let release = DYNAMICS_PARAMS[2];
        assert_eq!(clamp_param(release, 50.0), 100.0);
        assert_eq!(clamp_param(release, 1200.0), 999.0);

        let exp = DYNAMICS_PARAMS[5];
        assert!((clamp_param(exp, -120.0) + 99.0).abs() < 1e-5);
        assert!((clamp_param(exp, 25.0) - 20.0).abs() < 1e-5);
        assert_eq!(format_param(exp, -12.34), "-12.3");
        assert_eq!(parse_param(exp, "-12.3 dB"), Some(-12.3));
    }

    #[test]
    fn autolevel_ranges_clamp_and_step() {
        let rise = AUTOLEVEL_PARAMS[2];
        assert!((clamp_param(rise, 0.0) - 0.1).abs() < 1e-5);
        assert!((clamp_param(rise, 12.0) - 9.9).abs() < 1e-5);
        assert_eq!(format_param(rise, 1.24), "1.2");

        let headroom = AUTOLEVEL_PARAMS[1];
        assert!((clamp_param(headroom, 2.0) - 3.0).abs() < 1e-5);
        assert!((clamp_param(headroom, 13.0) - 12.0).abs() < 1e-5);
    }
}

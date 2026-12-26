//! Dynamics and Auto Level pop-out for one UCX II strip. Fake local state only.

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState, SliderValue};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::ActiveTheme;
use gpui_kit::component::Sizable as _;
use gpui_kit::*;

use crate::db::VolumeScale;
use crate::fader::{VolumeFader, VolumeFaderEvent};

const BOX_WIDTH: Pixels = px(60.);
const GAIN_FADER_HEIGHT: Pixels = px(72.);
const SLIDER_WIDTH: Pixels = px(120.);
const LABEL_WIDTH: Pixels = px(88.);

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
}

const DYNAMICS_PARAMS: [ParamSpec; 6] = [
    ParamSpec {
        id: "attack",
        label: "Attack",
        min: 0.0,
        max: 200.0,
        step: 1.0,
        decimals: 0,
        unit_db: false,
        default: 0.0,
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
    },
    ParamSpec {
        id: "comp-thres",
        label: "Comp. Thres.",
        min: -60.0,
        max: 0.0,
        step: 0.1,
        decimals: 1,
        unit_db: true,
        default: 0.0,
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
    },
];

struct ParamControl {
    spec: ParamSpec,
    value: f32,
    slider: Entity<SliderState>,
    input: Entity<InputState>,
}

/// Local Dynamics editor shown in the strip D pop-out.
pub struct DynamicsPanel {
    id: SharedString,
    dynamics: bool,
    autolevel: bool,
    gain: Entity<VolumeFader>,
    dynamics_params: [ParamControl; 6],
    autolevel_params: [ParamControl; 3],
    _subscriptions: Vec<Subscription>,
}

impl DynamicsPanel {
    pub fn new(id: impl Into<SharedString>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let id = id.into();
        let gain = cx.new(|cx| {
            VolumeFader::new(format!("{id}-gain"), "Gain", 0.0, window, cx)
                .scale(gain_scale())
                .height(GAIN_FADER_HEIGHT)
                .box_below()
                .input_width(BOX_WIDTH)
                .marks(&[])
                .disabled(true)
        });
        let mut subscriptions =
            vec![
                cx.subscribe(&gain, |this, _, event: &VolumeFaderEvent, cx| {
                    if !this.dynamics {
                        return;
                    }
                    let (VolumeFaderEvent::Change(_) | VolumeFaderEvent::Release(_)) = event;
                    cx.notify();
                }),
            ];

        let dynamics_params = DYNAMICS_PARAMS.map(|spec| make_param(spec, window, cx));
        let autolevel_params = AUTOLEVEL_PARAMS.map(|spec| make_param(spec, window, cx));

        for index in 0..6 {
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
            gain,
            dynamics_params,
            autolevel_params,
            _subscriptions: subscriptions,
        }
    }

    fn set_dynamics(&mut self, on: bool, cx: &mut Context<Self>) {
        self.dynamics = on;
        self.gain
            .update(cx, |fader, cx| fader.set_disabled(!on, cx));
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
        let (SliderEvent::Change(value) | SliderEvent::Release(value)) = event;
        let value = slider_f32(*value);
        self.set_param(dynamics_section, index, value, window, cx);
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

fn gain_scale() -> VolumeScale {
    VolumeScale {
        min_db: -30.0,
        max_db: 30.0,
        step_db: 0.1,
        neg_inf_db: -100.0,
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
        .child(
            div()
                .w(LABEL_WIDTH)
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(label),
        )
        .child(
            div()
                .w(SLIDER_WIDTH)
                .child(Slider::new(&param.slider).disabled(!enabled)),
        )
        .child(
            div()
                .w(BOX_WIDTH)
                .child(Input::new(&param.input).small().disabled(!enabled)),
        )
}

impl Render for DynamicsPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let id = self.id.clone();
        let dynamics_on = self.dynamics;
        let autolevel_on = self.autolevel;

        let mut body = div().flex().flex_col().gap_1().child(
            Switch::new(SharedString::from(format!("{id}-dynamics")))
                .small()
                .label("Dynamics")
                .checked(self.dynamics)
                .on_change(cx.listener(|this, checked, _, cx| {
                    this.set_dynamics(*checked, cx);
                })),
        );

        body = body.child(self.gain.clone());
        for index in 0..6 {
            body = body.child(param_row(
                &id,
                &self.dynamics_params[index],
                true,
                index,
                dynamics_on,
                &theme,
                cx,
            ));
        }

        body = body.child(
            Switch::new(SharedString::from(format!("{id}-autolevel")))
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
        let attack = DYNAMICS_PARAMS[0];
        assert_eq!(clamp_param(attack, -4.0), 0.0);
        assert_eq!(clamp_param(attack, 200.4), 200.0);
        assert_eq!(clamp_param(attack, 10.6), 11.0);

        let release = DYNAMICS_PARAMS[1];
        assert_eq!(clamp_param(release, 50.0), 100.0);
        assert_eq!(clamp_param(release, 1200.0), 999.0);

        let exp = DYNAMICS_PARAMS[4];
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

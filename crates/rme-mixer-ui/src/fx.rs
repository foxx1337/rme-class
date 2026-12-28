//! Reverb and echo controls for the right-hand mixer panel.

use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::select::{SearchableVec, Select, SelectEvent, SelectState};
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState, SliderValue};
use gpui_kit::component::{ActiveTheme, IndexPath, Sizable as _};
use gpui_kit::*;
use rme_ucxii::{ECHO_TYPES, REVERB_TYPES};

use crate::bind::{clamp_reverb_echo, ReverbEchoLive};
use crate::scale::scaled_px;

const BOX_WIDTH: Pixels = px(60.);
const SLIDER_WIDTH: Pixels = px(80.);
const LABEL_WIDTH: Pixels = px(78.);
const BOX_GAP: Pixels = px(6.);
const DROPDOWN_WIDTH: Pixels = px(148.);

/// GTK high-cut labels, with a space before kHz.
pub const ECHO_HIGHCUT_LABELS: &[&str] = &["Off", "16 kHz", "12 kHz", "8 kHz", "4 kHz", "2 kHz"];

#[derive(Clone, Copy)]
struct ParamSpec {
    id: &'static str,
    label: &'static str,
    min: f32,
    max: f32,
    step: f32,
    decimals: usize,
    unit_db: bool,
}

const REVERB_PARAMS: [ParamSpec; 12] = [
    ParamSpec {
        id: "predelay",
        label: "Pre Delay",
        min: 0.0,
        max: 999.0,
        step: 1.0,
        decimals: 0,
        unit_db: false,
    },
    ParamSpec {
        id: "lowcut",
        label: "Low Cut",
        min: 20.0,
        max: 500.0,
        step: 1.0,
        decimals: 0,
        unit_db: false,
    },
    ParamSpec {
        id: "roomscale",
        label: "Room Scale",
        min: 0.50,
        max: 3.00,
        step: 0.01,
        decimals: 2,
        unit_db: false,
    },
    ParamSpec {
        id: "attack",
        label: "Attack",
        min: 5.0,
        max: 400.0,
        step: 1.0,
        decimals: 0,
        unit_db: false,
    },
    ParamSpec {
        id: "hold",
        label: "Hold",
        min: 5.0,
        max: 400.0,
        step: 1.0,
        decimals: 0,
        unit_db: false,
    },
    ParamSpec {
        id: "release",
        label: "Release",
        min: 5.0,
        max: 400.0,
        step: 1.0,
        decimals: 0,
        unit_db: false,
    },
    ParamSpec {
        id: "highcut",
        label: "High Cut",
        min: 2000.0,
        max: 20000.0,
        step: 100.0,
        decimals: 0,
        unit_db: false,
    },
    ParamSpec {
        id: "time",
        label: "Time",
        min: 0.1,
        max: 4.9,
        step: 0.1,
        decimals: 1,
        unit_db: false,
    },
    ParamSpec {
        id: "highdamp",
        label: "High Damp",
        min: 2000.0,
        max: 20000.0,
        step: 100.0,
        decimals: 0,
        unit_db: false,
    },
    ParamSpec {
        id: "smooth",
        label: "Smooth",
        min: 0.0,
        max: 100.0,
        step: 1.0,
        decimals: 0,
        unit_db: false,
    },
    ParamSpec {
        id: "volume",
        label: "Volume",
        min: -65.0,
        max: 6.0,
        step: 0.1,
        decimals: 1,
        unit_db: true,
    },
    ParamSpec {
        id: "width",
        label: "Width",
        min: 0.00,
        max: 1.00,
        step: 0.01,
        decimals: 2,
        unit_db: false,
    },
];

const ECHO_PARAMS: [ParamSpec; 4] = [
    ParamSpec {
        id: "delay",
        label: "Delay",
        min: 0.0,
        max: 2.0,
        step: 0.001,
        decimals: 3,
        unit_db: false,
    },
    ParamSpec {
        id: "feedback",
        label: "Feedback",
        min: 0.0,
        max: 100.0,
        step: 1.0,
        decimals: 0,
        unit_db: false,
    },
    ParamSpec {
        id: "echo-volume",
        label: "Volume",
        min: -65.0,
        max: 6.0,
        step: 0.1,
        decimals: 1,
        unit_db: true,
    },
    ParamSpec {
        id: "echo-width",
        label: "Width",
        min: 0.00,
        max: 1.00,
        step: 0.01,
        decimals: 2,
        unit_db: false,
    },
];

struct ParamControl {
    spec: ParamSpec,
    value: f32,
    slider: Entity<SliderState>,
    input: Entity<InputState>,
    dragging: bool,
}

#[derive(Clone, Debug)]
pub enum ReverbEchoEvent {
    Edited,
}

/// Reverb and echo editor shown under Hardware in the right-hand panel.
pub struct ReverbEchoPanel {
    live: ReverbEchoLive,
    reverb_type: Entity<SelectState<SearchableVec<&'static str>>>,
    echo_type: Entity<SelectState<SearchableVec<&'static str>>>,
    echo_highcut: Entity<SelectState<SearchableVec<&'static str>>>,
    reverb_params: [ParamControl; 12],
    echo_params: [ParamControl; 4],
    applying: bool,
    ui_scale: f32,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<ReverbEchoEvent> for ReverbEchoPanel {}

impl ReverbEchoPanel {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let live = ReverbEchoLive::default();
        let reverb_type = select_static(REVERB_TYPES, 0, window, cx);
        let echo_type = select_static(ECHO_TYPES, 0, window, cx);
        let echo_highcut = select_static(ECHO_HIGHCUT_LABELS, 0, window, cx);
        let reverb_params = REVERB_PARAMS.map(|spec| make_param(spec, window, cx));
        let echo_params = ECHO_PARAMS.map(|spec| make_param(spec, window, cx));

        let mut subscriptions = Vec::new();
        subscriptions.push(subscribe_enum(
            cx,
            &reverb_type,
            REVERB_TYPES,
            |live, index| live.reverb_type = index,
        ));
        subscriptions.push(subscribe_enum(cx, &echo_type, ECHO_TYPES, |live, index| {
            live.echo_type = index
        }));
        subscriptions.push(subscribe_enum(
            cx,
            &echo_highcut,
            ECHO_HIGHCUT_LABELS,
            |live, index| live.echo_highcut = index,
        ));
        for index in 0..12 {
            subscribe_param(
                &reverb_params[index],
                true,
                index,
                window,
                cx,
                &mut subscriptions,
            );
        }
        for index in 0..4 {
            subscribe_param(
                &echo_params[index],
                false,
                index,
                window,
                cx,
                &mut subscriptions,
            );
        }

        let mut panel = Self {
            live,
            reverb_type,
            echo_type,
            echo_highcut,
            reverb_params,
            echo_params,
            applying: false,
            ui_scale: 1.0,
            _subscriptions: subscriptions,
        };
        panel.apply_values(window, cx);
        panel
    }

    pub fn live(&self) -> ReverbEchoLive {
        self.live.clone()
    }

    pub fn set_ui_scale(&mut self, scale: f32, cx: &mut Context<Self>) {
        if (self.ui_scale - scale).abs() > f32::EPSILON {
            self.ui_scale = scale;
            cx.notify();
        }
    }

    pub fn slider_dragging(&self) -> bool {
        self.reverb_params.iter().any(|param| param.dragging)
            || self.echo_params.iter().any(|param| param.dragging)
    }

    pub fn keep_dragged(&self, live: &mut ReverbEchoLive, current: &ReverbEchoLive) {
        if self.reverb_params[0].dragging {
            live.predelay = current.predelay;
        }
        if self.reverb_params[1].dragging {
            live.lowcut = current.lowcut;
        }
        if self.reverb_params[2].dragging {
            live.roomscale = current.roomscale;
        }
        if self.reverb_params[3].dragging {
            live.attack = current.attack;
        }
        if self.reverb_params[4].dragging {
            live.hold = current.hold;
        }
        if self.reverb_params[5].dragging {
            live.release = current.release;
        }
        if self.reverb_params[6].dragging {
            live.highcut = current.highcut;
        }
        if self.reverb_params[7].dragging {
            live.time = current.time;
        }
        if self.reverb_params[8].dragging {
            live.highdamp = current.highdamp;
        }
        if self.reverb_params[9].dragging {
            live.smooth = current.smooth;
        }
        if self.reverb_params[10].dragging {
            live.volume_db = current.volume_db;
        }
        if self.reverb_params[11].dragging {
            live.width = current.width;
        }
        if self.echo_params[0].dragging {
            live.delay = current.delay;
        }
        if self.echo_params[1].dragging {
            live.feedback = current.feedback;
        }
        if self.echo_params[2].dragging {
            live.echo_volume_db = current.echo_volume_db;
        }
        if self.echo_params[3].dragging {
            live.echo_width = current.echo_width;
        }
    }

    pub fn apply_live(
        &mut self,
        live: &ReverbEchoLive,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.live = clamp_reverb_echo(live.clone());
        self.applying = true;
        set_enum(&self.reverb_type, self.live.reverb_type, window, cx);
        set_enum(&self.echo_type, self.live.echo_type, window, cx);
        set_enum(&self.echo_highcut, self.live.echo_highcut, window, cx);
        self.apply_values(window, cx);
        self.applying = false;
        cx.notify();
    }

    fn apply_values(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let reverb = [
            self.live.predelay as f32,
            self.live.lowcut as f32,
            self.live.roomscale,
            self.live.attack as f32,
            self.live.hold as f32,
            self.live.release as f32,
            self.live.highcut as f32,
            self.live.time,
            self.live.highdamp as f32,
            self.live.smooth as f32,
            self.live.volume_db,
            self.live.width,
        ];
        let echo = [
            self.live.delay,
            self.live.feedback as f32,
            self.live.echo_volume_db,
            self.live.echo_width,
        ];
        for (index, value) in reverb.into_iter().enumerate() {
            self.set_param(true, index, value, window, cx, false);
        }
        for (index, value) in echo.into_iter().enumerate() {
            self.set_param(false, index, value, window, cx, false);
        }
    }

    fn toggle_reverb(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.applying {
            return;
        }
        self.live.reverb = on;
        cx.emit(ReverbEchoEvent::Edited);
        cx.notify();
    }

    fn toggle_echo(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.applying {
            return;
        }
        self.live.echo = on;
        cx.emit(ReverbEchoEvent::Edited);
        cx.notify();
    }

    fn reverb_param_enabled(&self, index: usize) -> bool {
        match index {
            2 => self.live.roomscale_enabled(),
            3 => self.live.attack_enabled(),
            4 => self.live.hold_enabled(),
            5 => self.live.release_enabled(),
            7 => self.live.time_enabled(),
            8 => self.live.highdamp_enabled(),
            _ => true,
        }
    }

    fn on_slider(
        &mut self,
        reverb_section: bool,
        index: usize,
        event: &SliderEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if reverb_section && !self.reverb_param_enabled(index) {
            return;
        }
        match event {
            SliderEvent::Change(value) => {
                self.param_mut(reverb_section, index).dragging = true;
                self.set_param(reverb_section, index, slider_f32(*value), window, cx, true);
            }
            SliderEvent::Release(value) => {
                self.param_mut(reverb_section, index).dragging = false;
                self.set_param(reverb_section, index, slider_f32(*value), window, cx, true);
            }
        }
    }

    fn on_input(
        &mut self,
        reverb_section: bool,
        index: usize,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if reverb_section && !self.reverb_param_enabled(index) {
            return;
        }
        match event {
            InputEvent::Change | InputEvent::PressEnter { .. } | InputEvent::Blur => {
                let text = self.param(reverb_section, index).input.read(cx).value();
                if let Some(value) =
                    parse_param(self.param(reverb_section, index).spec, text.as_ref())
                {
                    self.set_param(reverb_section, index, value, window, cx, true);
                }
                if !matches!(event, InputEvent::Change) {
                    self.write_param(reverb_section, index, window, cx);
                }
            }
            _ => {}
        }
    }

    fn on_wheel(
        &mut self,
        reverb_section: bool,
        index: usize,
        event: &ScrollEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if reverb_section && !self.reverb_param_enabled(index) {
            return;
        }
        let delta = event.delta.pixel_delta(px(20.));
        let axis = if delta.y != px(0.) { delta.y } else { delta.x };
        if axis == px(0.) {
            return;
        }
        let spec = self.param(reverb_section, index).spec;
        let steps = if event.modifiers.shift { 10.0 } else { 1.0 };
        let signed = if axis > px(0.) { steps } else { -steps };
        let next = self.param(reverb_section, index).value + signed * spec.step;
        self.set_param(reverb_section, index, next, window, cx, true);
        // Wheel always rewrites the box, even while it has focus. Same as VolumeFader.
        self.write_param(reverb_section, index, window, cx);
        cx.stop_propagation();
    }

    fn set_param(
        &mut self,
        reverb_section: bool,
        index: usize,
        value: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
        emit: bool,
    ) {
        let spec = self.param(reverb_section, index).spec;
        let value = clamp_param(spec, value);
        {
            let param = self.param_mut(reverb_section, index);
            param.value = value;
            param
                .slider
                .update(cx, |slider, cx| slider.set_value(value, window, cx));
        }
        self.store_param(reverb_section, index, value);
        if !self
            .param(reverb_section, index)
            .input
            .read(cx)
            .focus_handle(cx)
            .is_focused(window)
        {
            self.write_param(reverb_section, index, window, cx);
        }
        if emit && !self.applying {
            cx.emit(ReverbEchoEvent::Edited);
        }
        cx.notify();
    }

    fn store_param(&mut self, reverb_section: bool, index: usize, value: f32) {
        if reverb_section {
            match index {
                0 => self.live.predelay = value.round() as i16,
                1 => self.live.lowcut = value.round() as i16,
                2 => self.live.roomscale = value,
                3 => self.live.attack = value.round() as i16,
                4 => self.live.hold = value.round() as i16,
                5 => self.live.release = value.round() as i16,
                6 => self.live.highcut = value.round() as i16,
                7 => self.live.time = value,
                8 => self.live.highdamp = value.round() as i16,
                9 => self.live.smooth = value.round() as i16,
                10 => self.live.volume_db = value,
                11 => self.live.width = value,
                _ => {}
            }
        } else {
            match index {
                0 => self.live.delay = value,
                1 => self.live.feedback = value.round() as i16,
                2 => self.live.echo_volume_db = value,
                3 => self.live.echo_width = value,
                _ => {}
            }
        }
        self.live = clamp_reverb_echo(self.live.clone());
    }

    fn write_param(
        &mut self,
        reverb_section: bool,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let param = self.param(reverb_section, index);
        let text = format_param(param.spec, param.value);
        if param.input.read(cx).value().as_ref() != text {
            param
                .input
                .update(cx, |input, cx| input.set_value(text, window, cx));
        }
    }

    fn param(&self, reverb_section: bool, index: usize) -> &ParamControl {
        if reverb_section {
            &self.reverb_params[index]
        } else {
            &self.echo_params[index]
        }
    }

    fn param_mut(&mut self, reverb_section: bool, index: usize) -> &mut ParamControl {
        if reverb_section {
            &mut self.reverb_params[index]
        } else {
            &mut self.echo_params[index]
        }
    }
}

impl ReverbEchoPanel {
    pub fn reverb_body(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let scale = self.ui_scale;
        let mut body = div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                Checkbox::new("reverb-enabled")
                    .small()
                    .label("Enabled")
                    .checked(self.live.reverb)
                    .on_change(cx.listener(|this, on: &bool, _, cx| {
                        this.toggle_reverb(*on, cx);
                    })),
            )
            .child(labeled_select(
                "Type",
                Select::new(&self.reverb_type)
                    .small()
                    .menu_width(scaled_px(DROPDOWN_WIDTH, scale)),
            ));
        for index in 0..12 {
            let enabled = self.reverb_param_enabled(index);
            body = body.child(param_row(
                &self.reverb_params[index],
                true,
                index,
                enabled,
                &theme,
                scale,
                cx,
            ));
        }
        body
    }

    pub fn echo_body(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let scale = self.ui_scale;
        let mut body = div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                Checkbox::new("echo-enabled")
                    .small()
                    .label("Enabled")
                    .checked(self.live.echo)
                    .on_change(cx.listener(|this, on: &bool, _, cx| {
                        this.toggle_echo(*on, cx);
                    })),
            )
            .child(labeled_select(
                "Type",
                Select::new(&self.echo_type)
                    .small()
                    .menu_width(scaled_px(DROPDOWN_WIDTH, scale)),
            ));
        body = body.child(param_row(
            &self.echo_params[0],
            false,
            0,
            true,
            &theme,
            scale,
            cx,
        ));
        body = body.child(param_row(
            &self.echo_params[1],
            false,
            1,
            true,
            &theme,
            scale,
            cx,
        ));
        body = body.child(labeled_select(
            "High Cut",
            Select::new(&self.echo_highcut)
                .small()
                .menu_width(scaled_px(DROPDOWN_WIDTH, scale)),
        ));
        body = body.child(param_row(
            &self.echo_params[2],
            false,
            2,
            true,
            &theme,
            scale,
            cx,
        ));
        body = body.child(param_row(
            &self.echo_params[3],
            false,
            3,
            true,
            &theme,
            scale,
            cx,
        ));
        body
    }
}

impl Render for ReverbEchoPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let muted = cx.theme().muted_foreground;
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(Label::new("Reverb").text_color(muted))
            .child(self.reverb_body(cx))
            .child(Label::new("Echo").text_color(muted))
            .child(self.echo_body(cx))
    }
}

fn labeled_select(label: &'static str, select: impl IntoElement) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(Label::new(label))
        .child(select)
}

fn param_row(
    param: &ParamControl,
    reverb_section: bool,
    index: usize,
    enabled: bool,
    theme: &gpui_kit::component::Theme,
    scale: f32,
    cx: &mut Context<ReverbEchoPanel>,
) -> impl IntoElement {
    let label = if param.spec.unit_db {
        format!("{} dB", param.spec.label)
    } else {
        param.spec.label.to_string()
    };
    div()
        .id(SharedString::from(format!("fx-{}-row", param.spec.id)))
        .flex()
        .items_center()
        .gap_1()
        .on_scroll(cx.listener(move |this, event, window, cx| {
            this.on_wheel(reverb_section, index, event, window, cx);
        }))
        .child(
            div()
                .w(scaled_px(LABEL_WIDTH, scale))
                .text_xs()
                .whitespace_nowrap()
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

fn make_param(
    spec: ParamSpec,
    window: &mut Window,
    cx: &mut Context<ReverbEchoPanel>,
) -> ParamControl {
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
    reverb_section: bool,
    index: usize,
    window: &mut Window,
    cx: &mut Context<ReverbEchoPanel>,
    subscriptions: &mut Vec<Subscription>,
) {
    subscriptions.push(cx.subscribe_in(
        &param.slider,
        window,
        move |this, _, event: &SliderEvent, window, cx| {
            this.on_slider(reverb_section, index, event, window, cx);
        },
    ));
    subscriptions.push(cx.subscribe_in(
        &param.input,
        window,
        move |this, _, event: &InputEvent, window, cx| {
            this.on_input(reverb_section, index, event, window, cx);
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

fn select_static(
    labels: &'static [&'static str],
    index: usize,
    window: &mut Window,
    cx: &mut Context<ReverbEchoPanel>,
) -> Entity<SelectState<SearchableVec<&'static str>>> {
    cx.new(|cx| {
        SelectState::new(
            SearchableVec::new(labels.to_vec()),
            Some(IndexPath::new(index)),
            window,
            cx,
        )
    })
}

fn subscribe_enum(
    cx: &mut Context<ReverbEchoPanel>,
    select: &Entity<SelectState<SearchableVec<&'static str>>>,
    labels: &'static [&'static str],
    assign: fn(&mut ReverbEchoLive, i16),
) -> Subscription {
    cx.subscribe(select, move |this, _, event, cx| {
        if this.applying {
            return;
        }
        let SelectEvent::Confirm(value) = event;
        if let Some(name) = value {
            if let Some(index) = labels.iter().position(|label| label == name) {
                assign(&mut this.live, index as i16);
                this.live = clamp_reverb_echo(this.live.clone());
                cx.emit(ReverbEchoEvent::Edited);
                cx.notify();
            }
        }
    })
}

fn set_enum(
    select: &Entity<SelectState<SearchableVec<&'static str>>>,
    value: i16,
    window: &mut Window,
    cx: &mut Context<ReverbEchoPanel>,
) {
    let index = value.max(0) as usize;
    select.update(cx, |select, cx| {
        select.set_selected_index(Some(IndexPath::new(index)), window, cx);
    });
}

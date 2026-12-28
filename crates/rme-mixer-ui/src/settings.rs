//! Settings pop-out for one UCX II strip category. Fake local state only.

use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::select::{SearchableVec, Select, SelectEvent, SelectState};
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState, SliderValue};
use gpui_kit::component::ActiveTheme;
use gpui_kit::component::IndexPath;
use gpui_kit::component::Sizable as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::db::VolumeScale;
use crate::fader::{VolumeFader, VolumeFaderEvent};
use crate::live::SettingsValues;
use crate::pair::VolumePair;
use crate::scale::scaled_px;
use crate::strip::StripCategory;

/// Settings fader travel, fitted to the shorter strip.
const SETTINGS_FADER_HEIGHT: Pixels = px(110.);
/// Gain and FX boxes sit under the slider and fit values such as `-50.2`.
const SETTINGS_BOX_WIDTH: Pixels = px(60.);
/// Volume cal uses 0.01 dB, so the box must fit values such as `-6.00`.
const VOLUME_CAL_BOX_WIDTH: Pixels = px(52.);
const CROSSFEED_MIN: i16 = 0;
/// UCX II, oscmix, and TotalMix use 0=off and 1…5.
const CROSSFEED_MAX: i16 = 5;
/// Small Input padding leaves 15 px in a 33 px box, which clips `10`.
const CROSSFEED_BOX_WIDTH: Pixels = px(38.);
const CROSSFEED_SLIDER_MIN_WIDTH: Pixels = px(56.);
/// Mix/stereo width from oscmix and `rme-ucxii`: −100 reversed … 100 full stereo.
const WIDTH_MIN: i16 = -100;
const WIDTH_MAX: i16 = 100;
const WIDTH_DEFAULT: i16 = 100;
const WIDTH_BOX_WIDTH: Pixels = px(52.);
const WIDTH_SLIDER_MIN_WIDTH: Pixels = px(76.);
const REFLEVEL_DROPDOWN_WIDTH: Pixels = px(96.);

fn gain_scale(max_db: f32) -> VolumeScale {
    VolumeScale {
        min_db: 0.0,
        max_db,
        step_db: 0.1,
        neg_inf_db: -1.0,
    }
}

fn volume_cal_scale() -> VolumeScale {
    VolumeScale {
        min_db: -6.0,
        max_db: 6.0,
        step_db: 0.01,
        neg_inf_db: -100.0,
    }
}

/// Local settings editor shown in the strip Settings pop-out.
pub struct SettingsPanel {
    id: SharedString,
    category: StripCategory,
    pair: Entity<VolumePair>,
    phantom_48v: bool,
    hi_z: bool,
    autoset: bool,
    ms_proc: bool,
    phase_l: bool,
    phase_r: bool,
    reflevel: usize,
    crossfeed: i16,
    width: i16,
    gain_db: f32,
    fx_db: f32,
    volume_cal_db: f32,
    gain: Option<Entity<VolumeFader>>,
    fx: Entity<VolumeFader>,
    volume_cal: Option<Entity<VolumeFader>>,
    crossfeed_slider: Option<Entity<SliderState>>,
    crossfeed_input: Option<Entity<InputState>>,
    width_slider: Option<Entity<SliderState>>,
    width_input: Option<Entity<InputState>>,
    reflevel_select: Option<Entity<SelectState<SearchableVec<&'static str>>>>,
    width_dragging: bool,
    crossfeed_dragging: bool,
    /// Selected Submix is a stereo pair. Mix width needs a stereo destination.
    submix_stereo: bool,
    ui_scale: f32,
    _subscriptions: Vec<Subscription>,
}

impl SettingsPanel {
    pub fn new(
        id: impl Into<SharedString>,
        category: StripCategory,
        pair: Entity<VolumePair>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let id = id.into();
        let gain = category.gain_max_db().map(|max_db| {
            cx.new(|cx| {
                VolumeFader::new(format!("{id}-gain"), "Gain", 0.0, window, cx)
                    .scale(gain_scale(max_db))
                    .height(SETTINGS_FADER_HEIGHT)
                    .box_below()
                    .input_width(SETTINGS_BOX_WIDTH)
                    .marks(&[])
            })
        });
        let fx_label = if category.is_output() {
            "FX Return"
        } else {
            "FX Send"
        };
        let fx = cx.new(|cx| {
            VolumeFader::new(format!("{id}-fx"), fx_label, 0.0, window, cx)
                .scale(VolumeScale::mixer())
                .height(SETTINGS_FADER_HEIGHT)
                .box_below()
                .input_width(SETTINGS_BOX_WIDTH)
        });
        let volume_cal = category.has_output_trim().then(|| {
            cx.new(|cx| {
                VolumeFader::new(format!("{id}-cal"), "Vol cal", 0.0, window, cx)
                    .scale(volume_cal_scale())
                    .height(SETTINGS_FADER_HEIGHT)
                    .box_below()
                    .input_width(VOLUME_CAL_BOX_WIDTH)
                    .marks(&[0.0])
                    .sync_box(window, cx)
            })
        });
        let crossfeed_slider = category.has_output_trim().then(|| {
            cx.new(|_| {
                SliderState::new()
                    .min(CROSSFEED_MIN as f32)
                    .max(CROSSFEED_MAX as f32)
                    .step(1.0)
                    .default_value(0.0)
            })
        });
        let crossfeed_input = category
            .has_output_trim()
            .then(|| cx.new(|cx| InputState::new(window, cx).default_value("0")));
        let width_slider = category.has_mix_width().then(|| {
            cx.new(|_| {
                SliderState::new()
                    .min(WIDTH_MIN as f32)
                    .max(WIDTH_MAX as f32)
                    .step(1.0)
                    .default_value(WIDTH_DEFAULT as f32)
            })
        });
        let width_input = category.has_mix_width().then(|| {
            cx.new(|cx| InputState::new(window, cx).default_value(WIDTH_DEFAULT.to_string()))
        });
        let ref_names = category.reflevel_names();
        let reflevel_select = (!ref_names.is_empty()).then(|| {
            cx.new(|cx| {
                SelectState::new(
                    SearchableVec::new(ref_names.to_vec()),
                    Some(IndexPath::default()),
                    window,
                    cx,
                )
            })
        });
        let mut subscriptions = Vec::new();
        if let Some(gain) = &gain {
            subscriptions.push(cx.subscribe(gain, |this, _, event: &VolumeFaderEvent, cx| {
                let (VolumeFaderEvent::Change(db) | VolumeFaderEvent::Release(db)) = event;
                this.gain_db = *db;
                cx.notify();
            }));
        }
        subscriptions.push(cx.subscribe(&fx, |this, _, event: &VolumeFaderEvent, cx| {
            let (VolumeFaderEvent::Change(db) | VolumeFaderEvent::Release(db)) = event;
            this.fx_db = *db;
            cx.notify();
        }));
        if let Some(cal) = &volume_cal {
            subscriptions.push(cx.subscribe(cal, |this, _, event: &VolumeFaderEvent, cx| {
                let (VolumeFaderEvent::Change(db) | VolumeFaderEvent::Release(db)) = event;
                this.volume_cal_db = *db;
                cx.notify();
            }));
        }
        if let Some(slider) = &crossfeed_slider {
            subscriptions.push(cx.subscribe_in(
                slider,
                window,
                |this, _, event: &SliderEvent, window, cx| match event {
                    SliderEvent::Change(value) => {
                        this.crossfeed_dragging = true;
                        this.set_crossfeed(slider_i16(*value), window, cx);
                    }
                    SliderEvent::Release(value) => {
                        this.crossfeed_dragging = false;
                        this.set_crossfeed(slider_i16(*value), window, cx);
                    }
                },
            ));
        }
        if let Some(input) = &crossfeed_input {
            subscriptions.push(cx.subscribe_in(
                input,
                window,
                |this, _, event: &InputEvent, window, cx| {
                    this.on_crossfeed_input(event, window, cx);
                },
            ));
        }
        if let Some(slider) = &width_slider {
            subscriptions.push(cx.subscribe_in(
                slider,
                window,
                |this, _, event: &SliderEvent, window, cx| match event {
                    SliderEvent::Change(value) => {
                        this.width_dragging = true;
                        this.set_width(slider_width(*value), window, cx);
                    }
                    SliderEvent::Release(value) => {
                        this.width_dragging = false;
                        this.set_width(slider_width(*value), window, cx);
                    }
                },
            ));
        }
        if let Some(input) = &width_input {
            subscriptions.push(cx.subscribe_in(
                input,
                window,
                |this, _, event: &InputEvent, window, cx| {
                    this.on_width_input(event, window, cx);
                },
            ));
        }
        if let Some(select) = &reflevel_select {
            subscriptions.push(cx.subscribe(select, |this, _, event, cx| {
                let SelectEvent::Confirm(value) = event;
                if let Some(name) = value {
                    if let Some(index) = this
                        .category
                        .reflevel_names()
                        .iter()
                        .position(|choice| choice == name)
                    {
                        this.reflevel = index;
                        cx.notify();
                    }
                }
            }));
        }
        if category.is_output() || category.has_mix_width() {
            subscriptions.push(cx.observe(&pair, |_, _, cx| cx.notify()));
        }

        Self {
            id,
            category,
            pair,
            phantom_48v: false,
            hi_z: false,
            autoset: false,
            ms_proc: false,
            phase_l: false,
            phase_r: false,
            reflevel: 0,
            crossfeed: 0,
            width: WIDTH_DEFAULT,
            gain_db: 0.0,
            fx_db: 0.0,
            volume_cal_db: 0.0,
            gain,
            fx,
            volume_cal,
            crossfeed_slider,
            crossfeed_input,
            width_slider,
            width_input,
            reflevel_select,
            width_dragging: false,
            crossfeed_dragging: false,
            submix_stereo: true,
            ui_scale: 1.0,
            _subscriptions: subscriptions,
        }
    }

    fn stereo(&self, cx: &App) -> bool {
        self.pair.read(cx).volume().stereo
    }

    pub fn set_submix_stereo(&mut self, stereo: bool, cx: &mut Context<Self>) {
        if self.submix_stereo != stereo {
            self.submix_stereo = stereo;
            cx.notify();
        }
    }

    pub fn set_ui_scale(&mut self, scale: f32, cx: &mut Context<Self>) {
        if (self.ui_scale - scale).abs() <= f32::EPSILON {
            return;
        }
        self.ui_scale = scale;
        if let Some(gain) = &self.gain {
            gain.update(cx, |fader, cx| fader.set_ui_scale(scale, cx));
        }
        self.fx
            .update(cx, |fader, cx| fader.set_ui_scale(scale, cx));
        if let Some(cal) = &self.volume_cal {
            cal.update(cx, |fader, cx| fader.set_ui_scale(scale, cx));
        }
        cx.notify();
    }

    pub fn slider_dragging(&self, cx: &App) -> bool {
        self.gain
            .as_ref()
            .is_some_and(|gain| gain.read(cx).is_dragging())
            || self.fx.read(cx).is_dragging()
            || self
                .volume_cal
                .as_ref()
                .is_some_and(|cal| cal.read(cx).is_dragging())
            || self.width_dragging
            || self.crossfeed_dragging
    }

    pub fn keep_dragged(
        &self,
        live: &mut crate::live::SettingsValues,
        current: &crate::live::SettingsValues,
        cx: &App,
    ) {
        if self
            .gain
            .as_ref()
            .is_some_and(|gain| gain.read(cx).is_dragging())
        {
            live.gain_db = current.gain_db;
        }
        if self.fx.read(cx).is_dragging() {
            live.fx_db = current.fx_db;
        }
        if self
            .volume_cal
            .as_ref()
            .is_some_and(|cal| cal.read(cx).is_dragging())
        {
            live.volume_cal_db = current.volume_cal_db;
        }
        if self.width_dragging {
            live.width = current.width;
        }
        if self.crossfeed_dragging {
            live.crossfeed = current.crossfeed;
        }
    }

    pub fn values(&self) -> SettingsValues {
        SettingsValues {
            phantom_48v: self.phantom_48v,
            hi_z: self.hi_z,
            autoset: self.autoset,
            ms_proc: self.ms_proc,
            phase_l: self.phase_l,
            phase_r: self.phase_r,
            reflevel: self.reflevel,
            crossfeed: self.crossfeed,
            width: self.width,
            gain_db: self.gain_db,
            fx_db: self.fx_db,
            volume_cal_db: self.volume_cal_db,
        }
    }

    pub fn apply(&mut self, values: SettingsValues, window: &mut Window, cx: &mut Context<Self>) {
        self.phantom_48v = values.phantom_48v;
        self.hi_z = values.hi_z;
        self.autoset = values.autoset;
        self.ms_proc = values.ms_proc;
        self.phase_l = values.phase_l;
        self.phase_r = values.phase_r;
        self.reflevel = values.reflevel;
        self.crossfeed = clamp_crossfeed(values.crossfeed);
        self.width = clamp_width(values.width);
        self.gain_db = values.gain_db;
        self.fx_db = values.fx_db;
        self.volume_cal_db = values.volume_cal_db;
        if let Some(gain) = &self.gain {
            gain.update(cx, |fader, cx| fader.set_value_db(self.gain_db, window, cx));
        }
        self.fx
            .update(cx, |fader, cx| fader.set_value_db(self.fx_db, window, cx));
        if let Some(cal) = &self.volume_cal {
            cal.update(cx, |fader, cx| {
                fader.set_value_db(self.volume_cal_db, window, cx)
            });
        }
        if let Some(select) = &self.reflevel_select {
            select.update(cx, |select, cx| {
                select.set_selected_index(Some(IndexPath::new(self.reflevel)), window, cx);
            });
        }
        if let Some(slider) = &self.crossfeed_slider {
            slider.update(cx, |slider, cx| {
                slider.set_value(self.crossfeed as f32, window, cx);
            });
        }
        self.write_crossfeed_input(window, cx);
        if let Some(slider) = &self.width_slider {
            slider.update(cx, |slider, cx| {
                slider.set_value(self.width as f32, window, cx);
            });
        }
        self.write_width_input(window, cx);
        cx.notify();
    }

    fn xfeed_enabled(&self, cx: &App) -> bool {
        self.stereo(cx)
    }

    fn set_crossfeed(&mut self, value: i16, window: &mut Window, cx: &mut Context<Self>) {
        if !self.xfeed_enabled(cx) {
            return;
        }
        let value = clamp_crossfeed(value);
        self.crossfeed = value;
        if let Some(slider) = &self.crossfeed_slider {
            slider.update(cx, |slider, cx| {
                slider.set_value(value as f32, window, cx);
            });
        }
        if let Some(input) = &self.crossfeed_input {
            if !input.read(cx).focus_handle(cx).is_focused(window) {
                self.write_crossfeed_input(window, cx);
            }
        }
        cx.notify();
    }

    fn write_crossfeed_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(input) = &self.crossfeed_input else {
            return;
        };
        let text = self.crossfeed.to_string();
        if input.read(cx).value().as_ref() != text {
            input.update(cx, |input, cx| input.set_value(text, window, cx));
        }
    }

    fn on_crossfeed_input(
        &mut self,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.xfeed_enabled(cx) {
            return;
        }
        match event {
            InputEvent::Change | InputEvent::PressEnter { .. } | InputEvent::Blur => {
                let Some(input) = &self.crossfeed_input else {
                    return;
                };
                let text = input.read(cx).value();
                if let Some(value) = parse_crossfeed(text.as_ref()) {
                    self.set_crossfeed(value, window, cx);
                }
                if !matches!(event, InputEvent::Change) {
                    self.write_crossfeed_input(window, cx);
                }
            }
            _ => {}
        }
    }

    fn on_crossfeed_wheel(
        &mut self,
        event: &ScrollEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.xfeed_enabled(cx) {
            return;
        }
        let delta = event.delta.pixel_delta(px(20.));
        let axis = if delta.y != px(0.) { delta.y } else { delta.x };
        if axis == px(0.) {
            return;
        }
        let step = if event.modifiers.shift { 10 } else { 1 };
        let signed = if axis > px(0.) { step } else { -step };
        self.set_crossfeed(self.crossfeed.saturating_add(signed), window, cx);
        cx.stop_propagation();
    }

    fn width_enabled(&self, cx: &App) -> bool {
        self.stereo(cx) && self.submix_stereo
    }

    fn set_width(&mut self, value: i16, window: &mut Window, cx: &mut Context<Self>) {
        if !self.width_enabled(cx) {
            return;
        }
        let value = clamp_width(value);
        self.width = value;
        if let Some(slider) = &self.width_slider {
            slider.update(cx, |slider, cx| {
                slider.set_value(value as f32, window, cx);
            });
        }
        if let Some(input) = &self.width_input {
            if !input.read(cx).focus_handle(cx).is_focused(window) {
                self.write_width_input(window, cx);
            }
        }
        cx.notify();
    }

    fn write_width_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(input) = &self.width_input else {
            return;
        };
        let text = self.width.to_string();
        if input.read(cx).value().as_ref() != text {
            input.update(cx, |input, cx| input.set_value(text, window, cx));
        }
    }

    fn on_width_input(&mut self, event: &InputEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.width_enabled(cx) {
            return;
        }
        match event {
            InputEvent::Change | InputEvent::PressEnter { .. } | InputEvent::Blur => {
                let Some(input) = &self.width_input else {
                    return;
                };
                let text = input.read(cx).value();
                if let Some(value) = parse_width(text.as_ref()) {
                    self.set_width(value, window, cx);
                }
                if !matches!(event, InputEvent::Change) {
                    self.write_width_input(window, cx);
                }
            }
            _ => {}
        }
    }

    fn on_width_wheel(&mut self, event: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.width_enabled(cx) {
            return;
        }
        let delta = event.delta.pixel_delta(px(20.));
        let axis = if delta.y != px(0.) { delta.y } else { delta.x };
        if axis == px(0.) {
            return;
        }
        let step = if event.modifiers.shift { 10 } else { 1 };
        let signed = if axis > px(0.) { step } else { -step };
        self.set_width(self.width.saturating_add(signed), window, cx);
        cx.stop_propagation();
    }
}

pub(crate) fn clamp_crossfeed(value: i16) -> i16 {
    value.clamp(CROSSFEED_MIN, CROSSFEED_MAX)
}

fn parse_crossfeed(text: &str) -> Option<i16> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    trimmed
        .parse::<i16>()
        .ok()
        .or_else(|| {
            trimmed
                .parse::<f32>()
                .ok()
                .map(|value| value.round() as i16)
        })
        .map(clamp_crossfeed)
}

fn slider_i16(value: SliderValue) -> i16 {
    clamp_crossfeed(slider_raw(value).round() as i16)
}

fn clamp_width(value: i16) -> i16 {
    value.clamp(WIDTH_MIN, WIDTH_MAX)
}

fn parse_width(text: &str) -> Option<i16> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    trimmed
        .parse::<i16>()
        .ok()
        .or_else(|| {
            trimmed
                .parse::<f32>()
                .ok()
                .map(|value| value.round() as i16)
        })
        .map(clamp_width)
}

fn slider_width(value: SliderValue) -> i16 {
    clamp_width(slider_raw(value).round() as i16)
}

fn slider_raw(value: SliderValue) -> f32 {
    match value {
        SliderValue::Single(value) => value,
        SliderValue::Range(start, _) => start,
    }
}

impl Render for SettingsPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let stereo = self.stereo(cx);
        let xfeed_enabled = stereo;
        let width_enabled = self.width_enabled(cx);
        let category = self.category;
        let id = self.id.clone();
        let scale = self.ui_scale;

        let mut body = div().flex().flex_col().gap_2();

        if category.has_48v() {
            body = body.child(
                Checkbox::new(SharedString::from(format!("{id}-48v")))
                    .small()
                    .label("48V")
                    .tooltip("Phantom power")
                    .checked(self.phantom_48v)
                    .on_change(cx.listener(|this, checked, _, cx| {
                        this.phantom_48v = *checked;
                        cx.notify();
                    })),
            );
        }
        if category.has_hiz() {
            body = body.child(
                Checkbox::new(SharedString::from(format!("{id}-hiz")))
                    .small()
                    .label("Instr. / hi-Z")
                    .checked(self.hi_z)
                    .on_change(cx.listener(|this, checked, _, cx| {
                        this.hi_z = *checked;
                        cx.notify();
                    })),
            );
        }
        if let Some(select) = &self.reflevel_select {
            body = body.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child("Reflevel"),
                    )
                    .child(
                        div()
                            .w(scaled_px(REFLEVEL_DROPDOWN_WIDTH, scale))
                            .child(Select::new(select).small()),
                    ),
            );
        }
        if category.has_autoset() {
            body = body.child(
                Checkbox::new(SharedString::from(format!("{id}-autoset")))
                    .small()
                    .label("Autoset")
                    .tooltip("Automatically set the input gain")
                    .checked(self.autoset)
                    .on_change(cx.listener(|this, checked, _, cx| {
                        this.autoset = *checked;
                        cx.notify();
                    })),
            );
        }

        let mut faders = div().flex().gap_2().items_end();
        if let Some(gain) = &self.gain {
            faders = faders.child(gain.clone());
        }
        faders = faders.child(self.fx.clone());
        if let Some(cal) = &self.volume_cal {
            faders = faders.child(cal.clone());
        }
        body = body.child(faders);

        if stereo && category.has_ms() {
            body = body.child(
                Checkbox::new(SharedString::from(format!("{id}-ms")))
                    .small()
                    .label("M/S Proc.")
                    .checked(self.ms_proc)
                    .on_change(cx.listener(|this, checked, _, cx| {
                        this.ms_proc = *checked;
                        cx.notify();
                    })),
            );
        }

        let mut phase = div().flex().gap_1().items_center().child(
            Checkbox::new(SharedString::from(format!("{id}-phase-l")))
                .small()
                .label(if stereo { "Phase L" } else { "Phase" })
                .checked(self.phase_l)
                .on_change(cx.listener(|this, checked, _, cx| {
                    this.phase_l = *checked;
                    cx.notify();
                })),
        );
        if stereo {
            phase = phase.child(
                Checkbox::new(SharedString::from(format!("{id}-phase-r")))
                    .small()
                    .label("Phase R")
                    .checked(self.phase_r)
                    .on_change(cx.listener(|this, checked, _, cx| {
                        this.phase_r = *checked;
                        cx.notify();
                    })),
            );
        }
        body = body.child(phase);

        if let (Some(slider), Some(input)) = (&self.width_slider, &self.width_input) {
            body = body.child(
                div()
                    .id(SharedString::from(format!("{id}-width-row")))
                    .flex()
                    .items_center()
                    .gap_4()
                    .when(width_enabled, |this| {
                        this.on_scroll(cx.listener(Self::on_width_wheel))
                    })
                    .when(!width_enabled, |this| this.opacity(0.55))
                    .child(
                        div()
                            .text_xs()
                            .whitespace_nowrap()
                            .text_color(theme.muted_foreground)
                            .child("Width"),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(scaled_px(WIDTH_SLIDER_MIN_WIDTH, scale))
                            .child(Slider::new(slider).w_full().disabled(!width_enabled)),
                    )
                    .child(
                        div()
                            .w(scaled_px(WIDTH_BOX_WIDTH, scale))
                            .child(Input::new(input).small().disabled(!width_enabled)),
                    ),
            );
        }

        if let (Some(slider), Some(input)) = (&self.crossfeed_slider, &self.crossfeed_input) {
            body = body.child(
                div()
                    .id(SharedString::from(format!("{id}-xf-row")))
                    .flex()
                    .items_center()
                    .gap_4()
                    .when(xfeed_enabled, |this| {
                        this.on_scroll(cx.listener(Self::on_crossfeed_wheel))
                    })
                    .when(!xfeed_enabled, |this| this.opacity(0.55))
                    .child(
                        div()
                            .text_xs()
                            .whitespace_nowrap()
                            .text_color(theme.muted_foreground)
                            .child("xfeed"),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(scaled_px(CROSSFEED_SLIDER_MIN_WIDTH, scale))
                            .child(Slider::new(slider).w_full().disabled(!xfeed_enabled)),
                    )
                    .child(
                        div()
                            .w(scaled_px(CROSSFEED_BOX_WIDTH, scale))
                            .flex_shrink_0()
                            .child(Input::new(input).small().disabled(!xfeed_enabled)),
                    ),
            );
        }

        body
    }
}

#[cfg(test)]
mod tests {
    use super::{clamp_crossfeed, clamp_width, parse_crossfeed, parse_width};

    #[test]
    fn crossfeed_clamps_to_existing_range() {
        assert_eq!(clamp_crossfeed(-3), 0);
        assert_eq!(clamp_crossfeed(0), 0);
        assert_eq!(clamp_crossfeed(5), 5);
        assert_eq!(clamp_crossfeed(10), 5);
        assert_eq!(clamp_crossfeed(14), 5);
        assert_eq!(parse_crossfeed("4"), Some(4));
        assert_eq!(parse_crossfeed("7"), Some(5));
        assert_eq!(parse_crossfeed(" 11 "), Some(5));
        assert_eq!(parse_crossfeed(""), None);
    }

    #[test]
    fn width_clamps_to_oscmix_range() {
        assert_eq!(clamp_width(-140), -100);
        assert_eq!(clamp_width(-100), -100);
        assert_eq!(clamp_width(0), 0);
        assert_eq!(clamp_width(100), 100);
        assert_eq!(clamp_width(140), 100);
        assert_eq!(parse_width("-40"), Some(-40));
        assert_eq!(parse_width(" 120 "), Some(100));
        assert_eq!(parse_width(""), None);
    }
}

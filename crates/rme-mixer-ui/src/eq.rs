//! EQ pop-out for one UCX II strip. Fake local state only.

use gpui_kit::component::button::Button;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::select::{SearchableVec, Select, SelectEvent, SelectState};
use gpui_kit::component::ActiveTheme;
use gpui_kit::component::Disableable as _;
use gpui_kit::component::IndexPath;
use gpui_kit::component::Sizable as _;
use gpui_kit::*;

use crate::db::VolumeScale;
use crate::fader::{VolumeFader, VolumeFaderEvent, INPUT_WIDTH, TRACK_HIT_WIDTH};
use crate::live::EqValues;
use crate::scale::{scaled, scaled_px};
use crate::strip::StripCategory;

const LOWCUT_SLOPES: [&str; 4] = ["6 dB/o", "12 dB/o", "18 dB/o", "24 dB/o"];
const BAND1_TYPES: [&str; 4] = ["Peak", "Low Shelf", "High Pass", "Low Pass"];
const BAND3_TYPES: [&str; 4] = ["Peak", "High Shelf", "Low Pass", "High Pass"];
const EQ_FADER_HEIGHT: Pixels = px(56.);
const PLOT_HEIGHT: Pixels = px(72.);
const EQ_LABEL_WIDTH: Pixels = px(36.);
const EQ_BAND_WIDTH: Pixels = px(92.);
const EQ_GAIN_INPUT_WIDTH: Pixels = px(52.);
const EQ_FADER_WIDTH: Pixels = px(TRACK_HIT_WIDTH + 4. + INPUT_WIDTH);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FilterType {
    Peak,
    LowShelf,
    HighShelf,
    LowPass,
    HighPass,
}

#[derive(Clone, Copy)]
struct EqBand {
    kind: FilterType,
    freq: f32,
    gain_db: f32,
    q: f32,
}

impl EqBand {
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

fn gain_scale() -> VolumeScale {
    VolumeScale {
        min_db: -20.0,
        max_db: 20.0,
        step_db: 0.1,
        neg_inf_db: -100.0,
    }
}

fn band_type_name(band: usize, index: usize) -> &'static str {
    match band {
        0 => BAND1_TYPES[index.min(3)],
        2 => BAND3_TYPES[index.min(3)],
        _ => "Peak",
    }
}

fn filter_type(band: usize, index: usize) -> FilterType {
    match (band, index) {
        (0, 1) => FilterType::LowShelf,
        (0, 2) | (2, 3) => FilterType::HighPass,
        (0, 3) | (2, 2) => FilterType::LowPass,
        (2, 1) => FilterType::HighShelf,
        _ => FilterType::Peak,
    }
}

/// Local EQ editor shown in the strip EQ pop-out.
pub struct EqPanel {
    id: SharedString,
    category: StripCategory,
    eq: bool,
    bands: [EqBand; 3],
    band_type: [usize; 3],
    gains: [Entity<VolumeFader>; 3],
    freqs: [Entity<InputState>; 3],
    qs: [Entity<InputState>; 3],
    lowcut: bool,
    lowcut_slope: usize,
    lowcut_freq: i16,
    lowcut_freq_input: Entity<InputState>,
    slope: Entity<SelectState<SearchableVec<&'static str>>>,
    ui_scale: f32,
    _subscriptions: Vec<Subscription>,
}

impl EqPanel {
    pub fn new(
        id: impl Into<SharedString>,
        category: StripCategory,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let id = id.into();
        let defaults = [
            EqBand {
                kind: FilterType::Peak,
                freq: 100.0,
                gain_db: 0.0,
                q: 0.7,
            },
            EqBand {
                kind: FilterType::Peak,
                freq: 1000.0,
                gain_db: 0.0,
                q: 0.7,
            },
            EqBand {
                kind: FilterType::Peak,
                freq: 8000.0,
                gain_db: 0.0,
                q: 0.7,
            },
        ];
        let gains = [
            cx.new(|cx| {
                VolumeFader::new(format!("{id}-g1"), "1", 0.0, window, cx)
                    .scale(gain_scale())
                    .height(EQ_FADER_HEIGHT)
                    .input_width(EQ_GAIN_INPUT_WIDTH)
                    .marks(&[0.0])
                    .disabled(true)
            }),
            cx.new(|cx| {
                VolumeFader::new(format!("{id}-g2"), "2", 0.0, window, cx)
                    .scale(gain_scale())
                    .height(EQ_FADER_HEIGHT)
                    .input_width(EQ_GAIN_INPUT_WIDTH)
                    .marks(&[0.0])
                    .disabled(true)
            }),
            cx.new(|cx| {
                VolumeFader::new(format!("{id}-g3"), "3", 0.0, window, cx)
                    .scale(gain_scale())
                    .height(EQ_FADER_HEIGHT)
                    .input_width(EQ_GAIN_INPUT_WIDTH)
                    .marks(&[0.0])
                    .disabled(true)
            }),
        ];
        let mut subscriptions: Vec<Subscription> = gains
            .iter()
            .enumerate()
            .map(|(index, gain)| {
                cx.subscribe(gain, move |this, _, event: &VolumeFaderEvent, cx| {
                    if !this.eq {
                        return;
                    }
                    let (VolumeFaderEvent::Change(db) | VolumeFaderEvent::Release(db)) = event;
                    this.bands[index].gain_db = *db;
                    cx.notify();
                })
            })
            .collect();

        let freqs = [
            cx.new(|cx| InputState::new(window, cx).default_value("100")),
            cx.new(|cx| InputState::new(window, cx).default_value("1000")),
            cx.new(|cx| InputState::new(window, cx).default_value("8000")),
        ];
        let qs = [
            cx.new(|cx| InputState::new(window, cx).default_value("0.7")),
            cx.new(|cx| InputState::new(window, cx).default_value("0.7")),
            cx.new(|cx| InputState::new(window, cx).default_value("0.7")),
        ];
        for band in 0..3 {
            subscriptions.push(cx.subscribe_in(
                &freqs[band],
                window,
                move |this, _, event: &InputEvent, window, cx| {
                    this.on_freq_input(band, event, window, cx);
                },
            ));
            subscriptions.push(cx.subscribe_in(
                &qs[band],
                window,
                move |this, _, event: &InputEvent, window, cx| {
                    this.on_q_input(band, event, window, cx);
                },
            ));
        }

        let lowcut_freq_input = cx.new(|cx| InputState::new(window, cx).default_value("80"));
        subscriptions.push(cx.subscribe_in(
            &lowcut_freq_input,
            window,
            |this, _, event: &InputEvent, window, cx| {
                this.on_lowcut_freq_input(event, window, cx);
            },
        ));

        let slope = cx.new(|cx| {
            SelectState::new(
                SearchableVec::new(LOWCUT_SLOPES.to_vec()),
                Some(IndexPath::new(1)),
                window,
                cx,
            )
        });
        subscriptions.push(cx.subscribe(&slope, |this, _, event, cx| {
            let SelectEvent::Confirm(value) = event;
            if this.eq && this.lowcut {
                if let Some(name) = value {
                    if let Some(index) = LOWCUT_SLOPES.iter().position(|slope| slope == name) {
                        this.lowcut_slope = index;
                        cx.notify();
                    }
                }
            }
        }));

        Self {
            id,
            category,
            eq: false,
            bands: defaults,
            band_type: [0, 0, 0],
            gains,
            freqs,
            qs,
            lowcut: false,
            lowcut_slope: 1,
            lowcut_freq: 80,
            lowcut_freq_input,
            slope,
            ui_scale: 1.0,
            _subscriptions: subscriptions,
        }
    }

    pub fn values(&self) -> EqValues {
        EqValues {
            eq: self.eq,
            band_type: self.band_type,
            gain_db: [
                self.bands[0].gain_db,
                self.bands[1].gain_db,
                self.bands[2].gain_db,
            ],
            freq: [self.bands[0].freq, self.bands[1].freq, self.bands[2].freq],
            q: [self.bands[0].q, self.bands[1].q, self.bands[2].q],
            lowcut: self.lowcut,
            lowcut_slope: self.lowcut_slope,
            lowcut_freq: self.lowcut_freq,
        }
    }

    pub fn set_ui_scale(&mut self, scale: f32, cx: &mut Context<Self>) {
        if (self.ui_scale - scale).abs() <= f32::EPSILON {
            return;
        }
        self.ui_scale = scale;
        for gain in &self.gains {
            gain.update(cx, |fader, cx| fader.set_ui_scale(scale, cx));
        }
    }

    pub fn slider_dragging(&self, cx: &App) -> bool {
        self.gains.iter().any(|gain| gain.read(cx).is_dragging())
    }

    pub fn keep_dragged(
        &self,
        live: &mut crate::live::EqValues,
        current: &crate::live::EqValues,
        cx: &App,
    ) {
        for band in 0..3 {
            if self.gains[band].read(cx).is_dragging() {
                live.gain_db[band] = current.gain_db[band];
            }
        }
    }

    pub fn apply(&mut self, values: EqValues, window: &mut Window, cx: &mut Context<Self>) {
        self.eq = values.eq;
        self.lowcut = values.lowcut;
        self.lowcut_slope = values.lowcut_slope.min(3);
        self.lowcut_freq = values.lowcut_freq.clamp(20, 500);
        for band in 0..3 {
            self.band_type[band] = values.band_type[band].min(3);
            self.bands[band].kind = filter_type(band, self.band_type[band]);
            self.bands[band].gain_db = values.gain_db[band];
            self.bands[band].freq = values.freq[band].clamp(20.0, 20000.0);
            self.bands[band].q = values.q[band].clamp(0.4, 9.9);
            self.gains[band].update(cx, |fader, cx| {
                fader.set_disabled(!self.eq, cx);
                fader.set_value_db(self.bands[band].gain_db, window, cx);
            });
            let freq = format!("{:.0}", self.bands[band].freq);
            self.freqs[band].update(cx, |input, cx| input.set_value(freq, window, cx));
            let q = format!("{:.1}", self.bands[band].q);
            self.qs[band].update(cx, |input, cx| input.set_value(q, window, cx));
        }
        self.slope.update(cx, |select, cx| {
            select.set_selected_index(Some(IndexPath::new(self.lowcut_slope)), window, cx);
        });
        let freq = self.lowcut_freq.to_string();
        self.lowcut_freq_input
            .update(cx, |input, cx| input.set_value(freq, window, cx));
        cx.notify();
    }

    fn on_freq_input(
        &mut self,
        band: usize,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.eq {
            return;
        }
        match event {
            InputEvent::Change | InputEvent::PressEnter { .. } | InputEvent::Blur => {
                if let Ok(freq) = self.freqs[band].read(cx).value().parse::<f32>() {
                    self.bands[band].freq = freq.clamp(20.0, 20000.0);
                    cx.notify();
                }
                if !matches!(event, InputEvent::Change) {
                    let text = format!("{:.0}", self.bands[band].freq);
                    self.freqs[band].update(cx, |input, cx| input.set_value(text, window, cx));
                }
            }
            _ => {}
        }
    }

    fn on_q_input(
        &mut self,
        band: usize,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.eq {
            return;
        }
        match event {
            InputEvent::Change | InputEvent::PressEnter { .. } | InputEvent::Blur => {
                if let Ok(q) = self.qs[band].read(cx).value().parse::<f32>() {
                    self.bands[band].q = (q * 10.0).round() / 10.0;
                    self.bands[band].q = self.bands[band].q.clamp(0.4, 9.9);
                    cx.notify();
                }
                if !matches!(event, InputEvent::Change) {
                    let text = format!("{:.1}", self.bands[band].q);
                    self.qs[band].update(cx, |input, cx| input.set_value(text, window, cx));
                }
            }
            _ => {}
        }
    }

    fn on_lowcut_freq_input(
        &mut self,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.eq || !self.lowcut {
            return;
        }
        match event {
            InputEvent::Change | InputEvent::PressEnter { .. } | InputEvent::Blur => {
                let text = self.lowcut_freq_input.read(cx).value();
                let digits = text.trim().trim_end_matches("Hz").trim();
                if let Ok(freq) = digits.parse::<i16>() {
                    self.lowcut_freq = freq.clamp(20, 500);
                    cx.notify();
                }
                if !matches!(event, InputEvent::Change) {
                    let text = self.lowcut_freq.to_string();
                    self.lowcut_freq_input
                        .update(cx, |input, cx| input.set_value(text, window, cx));
                }
            }
            _ => {}
        }
    }

    fn plot_bands(&self) -> [EqBand; 3] {
        let mut bands = self.bands;
        for (index, band) in bands.iter_mut().enumerate() {
            band.kind = filter_type(index, self.band_type[index]);
        }
        bands
    }
}

fn curve_db(bands: &[EqBand; 3], lowcut_order: usize, lowcut_freq: f32, x: f32, width: f32) -> f32 {
    let f2 = 10f64.powf(2.0 * (f64::from(x) * 3.0 / f64::from(width) + 1.3));
    let mut y = 1.0;
    for band in bands {
        y *= band.magnitude_power(f2);
    }
    if lowcut_order > 0 {
        const KN: [f64; 4] = [1.0, 0.655, 0.528, 0.457];
        let k = KN[lowcut_order - 1];
        let freq = f64::from(lowcut_freq);
        let lc = f2 / (f2 + k * k * freq * freq);
        for _ in 0..lowcut_order {
            y *= lc;
        }
    }
    (-10.0 * y.max(1e-12).log10()) as f32
}

impl Render for EqPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let id = self.id.clone();
        let scale = self.ui_scale;
        let eq_on = self.eq;
        let lowcut_on = self.eq && self.lowcut;
        let bands = self.plot_bands();
        let lowcut_order = if self.lowcut {
            self.lowcut_slope + 1
        } else {
            0
        };
        let lowcut_freq = f32::from(self.lowcut_freq);
        let grid = theme.border;
        let curve = theme.blue;
        let plot_bg = theme.muted;

        let mut body = div().flex().flex_col().gap_1().child(
            div().flex().items_center().justify_between().child(
                Checkbox::new(SharedString::from(format!("{id}-eq")))
                    .small()
                    .label("EQ")
                    .checked(self.eq)
                    .on_change(cx.listener(|this, checked, _, cx| {
                        this.eq = *checked;
                        for gain in &this.gains {
                            gain.update(cx, |fader, cx| fader.set_disabled(!this.eq, cx));
                        }
                        cx.notify();
                    })),
            ),
        );

        body = body.child(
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
                        let db = curve_db(&bands, lowcut_order, lowcut_freq, x as f32, width);
                        let y = height / 2.0 + db * height / 48.0;
                        let point = point(bounds.origin.x + px(x as f32), bounds.origin.y + px(y));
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
        );

        body = body.child(plot_freq_labels(theme.muted_foreground));

        let mut types = div()
            .flex()
            .gap_2()
            .mt_1()
            .child(div().w(scaled_px(EQ_LABEL_WIDTH, scale)));
        for band in 0..3 {
            let label = band_type_name(band, self.band_type[band]);
            types = types.child(
                div()
                    .w(scaled_px(EQ_BAND_WIDTH, scale))
                    .flex()
                    .justify_center()
                    .child(
                        Button::new(SharedString::from(format!("{id}-type-{band}")))
                            .small()
                            .w_full()
                            .label(label)
                            .disabled(!eq_on)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if this.eq && band != 1 {
                                    this.band_type[band] = (this.band_type[band] + 1) % 4;
                                    cx.notify();
                                }
                            })),
                    ),
            );
        }
        body = body.child(types);

        let mut gains = div().flex().gap_2().items_end().child(
            div()
                .w(scaled_px(EQ_LABEL_WIDTH, scale))
                .text_xs()
                .text_color(theme.muted_foreground)
                .child("Gain"),
        );
        for gain in &self.gains {
            gains = gains.child(
                div()
                    .w(scaled_px(EQ_BAND_WIDTH, scale))
                    .flex()
                    .justify_center()
                    .child(gain.clone()),
            );
        }
        body = body.child(gains);

        let mut freqs = div().flex().gap_2().items_center().child(
            div()
                .w(scaled_px(EQ_LABEL_WIDTH, scale))
                .text_xs()
                .text_color(theme.muted_foreground)
                .child("Freq"),
        );
        for freq in &self.freqs {
            freqs = freqs.child(
                div()
                    .w(scaled_px(EQ_BAND_WIDTH, scale))
                    .flex()
                    .justify_center()
                    .child(
                        div()
                            .w(scaled_px(EQ_FADER_WIDTH, scale))
                            .child(Input::new(freq).small().disabled(!eq_on)),
                    ),
            );
        }
        body = body.child(freqs);

        let mut qs = div().flex().gap_2().items_center().child(
            div()
                .w(scaled_px(EQ_LABEL_WIDTH, scale))
                .text_xs()
                .text_color(theme.muted_foreground)
                .child("Q"),
        );
        for q in &self.qs {
            qs = qs.child(
                div()
                    .w(scaled_px(EQ_BAND_WIDTH, scale))
                    .flex()
                    .justify_center()
                    .child(
                        div()
                            .w(scaled_px(EQ_FADER_WIDTH, scale))
                            .child(Input::new(q).small().disabled(!eq_on)),
                    ),
            );
        }
        body = body.child(qs);

        if self.category.has_lowcut() {
            body = body
                .child(
                    Checkbox::new(SharedString::from(format!("{id}-lowcut")))
                        .small()
                        .label("Low Cut")
                        .checked(self.lowcut)
                        .disabled(!eq_on)
                        .on_change(cx.listener(|this, checked, _, cx| {
                            if this.eq {
                                this.lowcut = *checked;
                                cx.notify();
                            }
                        })),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child("Slope"),
                        )
                        .child(
                            div()
                                .w(scaled(96., scale))
                                .child(Select::new(&self.slope).small().disabled(!lowcut_on)),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child("Frequency"),
                        )
                        .child(
                            div().w(scaled(72., scale)).child(
                                Input::new(&self.lowcut_freq_input)
                                    .small()
                                    .disabled(!lowcut_on),
                            ),
                        ),
                );
        }

        body
    }
}

/// Plot x for a frequency. The curve uses `freq = 10^(x/width * 3 + 1.3)`,
/// so 20 Hz is the left edge and 20 kHz is the right edge.
pub(crate) fn plot_freq_fraction(freq: f32) -> f32 {
    ((freq.log10() - 1.3) / 3.0).clamp(0.0, 1.0)
}

/// Frequency labels under the EQ and Room EQ plots.
/// 100 Hz, 1 kHz, and 10 kHz sit on those frequencies. 20k is the right edge.
pub(crate) fn plot_freq_labels(muted: Hsla) -> impl IntoElement {
    div()
        .relative()
        .w_full()
        .h(px(16.))
        .text_xs()
        .text_color(muted)
        .child(centered_freq_label("100", plot_freq_fraction(100.0)))
        .child(centered_freq_label("1k", plot_freq_fraction(1000.0)))
        .child(centered_freq_label("10k", plot_freq_fraction(10000.0)))
        .child(div().absolute().right_0().child("20k"))
}

fn centered_freq_label(label: &'static str, fraction: f32) -> impl IntoElement {
    div()
        .absolute()
        .left(relative(fraction))
        .w(px(0.))
        .flex()
        .justify_center()
        .child(label)
}

#[cfg(test)]
mod tests {
    use super::plot_freq_fraction;

    #[test]
    fn plot_axis_places_10k_before_the_20k_right_edge() {
        assert!((plot_freq_fraction(100.0) - 7.0 / 30.0).abs() < 0.01);
        assert!((plot_freq_fraction(1000.0) - 17.0 / 30.0).abs() < 0.01);
        assert!((plot_freq_fraction(10000.0) - 0.9).abs() < 0.01);
        assert!((plot_freq_fraction(20000.0) - 1.0).abs() < 0.01);
        let right = 10f32.powf(1.3 + 3.0);
        assert!((right - 19952.623).abs() < 1.0);
    }
}

//! EQ pop-out for one UCX II strip. Fake local state only.

use gpui_kit::base::Selectable;
use gpui_kit::component::button::Button;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::ActiveTheme;
use gpui_kit::component::Sizable as _;
use gpui_kit::*;

use crate::db::VolumeScale;
use crate::fader::{VolumeFader, VolumeFaderEvent};
use crate::strip::StripCategory;

const LOWCUT_SLOPES: [&str; 4] = ["6 dB/o", "12 dB/o", "18 dB/o", "24 dB/o"];
const BAND1_TYPES: [&str; 4] = ["Peak", "Low Shelf", "High Pass", "Low Pass"];
const BAND3_TYPES: [&str; 4] = ["Peak", "High Shelf", "Low Pass", "High Pass"];
const EQ_FADER_HEIGHT: Pixels = px(56.);
const PLOT_HEIGHT: Pixels = px(56.);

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
    lowcut: bool,
    lowcut_slope: usize,
    lowcut_freq: i16,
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
                    .marks(&[0.0])
            }),
            cx.new(|cx| {
                VolumeFader::new(format!("{id}-g2"), "2", 0.0, window, cx)
                    .scale(gain_scale())
                    .height(EQ_FADER_HEIGHT)
                    .marks(&[0.0])
            }),
            cx.new(|cx| {
                VolumeFader::new(format!("{id}-g3"), "3", 0.0, window, cx)
                    .scale(gain_scale())
                    .height(EQ_FADER_HEIGHT)
                    .marks(&[0.0])
            }),
        ];
        let subscriptions = gains
            .iter()
            .enumerate()
            .map(|(index, gain)| {
                cx.subscribe(gain, move |this, _, event: &VolumeFaderEvent, cx| {
                    let (VolumeFaderEvent::Change(db) | VolumeFaderEvent::Release(db)) = event;
                    this.bands[index].gain_db = *db;
                    cx.notify();
                })
            })
            .collect();

        Self {
            id,
            category,
            eq: false,
            bands: defaults,
            band_type: [0, 0, 0],
            gains,
            lowcut: false,
            lowcut_slope: 1,
            lowcut_freq: 80,
            _subscriptions: subscriptions,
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
                Switch::new(SharedString::from(format!("{id}-eq")))
                    .small()
                    .label("EQ")
                    .checked(self.eq)
                    .on_change(cx.listener(|this, checked, _, cx| {
                        this.eq = *checked;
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
                        window.paint_path(path, curve);
                    }
                },
            )
            .w_full()
            .h(PLOT_HEIGHT),
        );

        body = body.child(
            div()
                .flex()
                .justify_between()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child("100")
                .child("1k")
                .child("10k"),
        );

        let mut types = div()
            .flex()
            .gap_1()
            .child(div().w(px(36.)).text_xs().child("Type"));
        for band in 0..3 {
            let label = band_type_name(band, self.band_type[band]);
            types = types.child(
                Button::new(SharedString::from(format!("{id}-type-{band}")))
                    .small()
                    .label(label)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if band != 1 {
                            this.band_type[band] = (this.band_type[band] + 1) % 4;
                            cx.notify();
                        }
                    })),
            );
        }
        body = body.child(types);

        let mut gains = div().flex().gap_2().items_end().child(
            div()
                .w(px(36.))
                .text_xs()
                .text_color(theme.muted_foreground)
                .child("Gain"),
        );
        for gain in &self.gains {
            gains = gains.child(gain.clone());
        }
        body = body.child(gains);

        let mut freqs = div().flex().gap_1().items_center().child(
            div()
                .w(px(36.))
                .text_xs()
                .text_color(theme.muted_foreground)
                .child("Freq"),
        );
        for band in 0..3 {
            freqs = freqs.child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(
                        Button::new(SharedString::from(format!("{id}-freq-down-{band}")))
                            .small()
                            .label("−")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.bands[band].freq = (this.bands[band].freq - 10.0).max(20.0);
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .text_xs()
                            .child(format!("{:.0}", self.bands[band].freq)),
                    )
                    .child(
                        Button::new(SharedString::from(format!("{id}-freq-up-{band}")))
                            .small()
                            .label("+")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.bands[band].freq = (this.bands[band].freq + 10.0).min(20000.0);
                                cx.notify();
                            })),
                    ),
            );
        }
        body = body.child(freqs);

        let mut qs = div().flex().gap_1().items_center().child(
            div()
                .w(px(36.))
                .text_xs()
                .text_color(theme.muted_foreground)
                .child("Q"),
        );
        for band in 0..3 {
            qs = qs.child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(
                        Button::new(SharedString::from(format!("{id}-q-down-{band}")))
                            .small()
                            .label("−")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.bands[band].q = (this.bands[band].q - 0.1).max(0.4);
                                cx.notify();
                            })),
                    )
                    .child(div().text_xs().child(format!("{:.1}", self.bands[band].q)))
                    .child(
                        Button::new(SharedString::from(format!("{id}-q-up-{band}")))
                            .small()
                            .label("+")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.bands[band].q = (this.bands[band].q + 0.1).min(9.9);
                                cx.notify();
                            })),
                    ),
            );
        }
        body = body.child(qs);

        if self.category.has_lowcut() {
            body = body
                .child(
                    Switch::new(SharedString::from(format!("{id}-lowcut")))
                        .small()
                        .label("Low Cut")
                        .checked(self.lowcut)
                        .on_change(cx.listener(|this, checked, _, cx| {
                            this.lowcut = *checked;
                            cx.notify();
                        })),
                )
                .child(
                    div()
                        .flex()
                        .gap_1()
                        .children(LOWCUT_SLOPES.iter().enumerate().map(|(index, name)| {
                            Button::new(SharedString::from(format!("{id}-slope-{index}")))
                                .small()
                                .label(*name)
                                .selected(self.lowcut_slope == index)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.lowcut_slope = index;
                                    cx.notify();
                                }))
                        })),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(
                            Button::new(SharedString::from(format!("{id}-freq-down")))
                                .small()
                                .label("−")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.lowcut_freq = (this.lowcut_freq - 10).max(20);
                                    cx.notify();
                                })),
                        )
                        .child(div().text_xs().child(format!("{} Hz", self.lowcut_freq)))
                        .child(
                            Button::new(SharedString::from(format!("{id}-freq-up")))
                                .small()
                                .label("+")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.lowcut_freq = (this.lowcut_freq + 10).min(500);
                                    cx.notify();
                                })),
                        ),
                );
        }

        body
    }
}

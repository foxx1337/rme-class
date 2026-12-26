//! Settings pop-out for one UCX II strip category. Fake local state only.

use gpui_kit::base::Selectable;
use gpui_kit::component::button::Button;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::ActiveTheme;
use gpui_kit::component::Sizable as _;
use gpui_kit::*;

use crate::db::VolumeScale;
use crate::fader::{VolumeFader, VolumeFaderEvent};
use crate::pair::VolumePair;
use crate::strip::StripCategory;

/// Settings fader travel, fitted to the shorter strip.
const SETTINGS_FADER_HEIGHT: Pixels = px(110.);
/// Gain and FX boxes sit under the slider and fit values such as `-50.2`.
const SETTINGS_BOX_WIDTH: Pixels = px(60.);
/// Volume cal uses 0.01 dB, so the box must fit values such as `-6.00`.
const VOLUME_CAL_BOX_WIDTH: Pixels = px(52.);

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
    gain_db: f32,
    fx_db: f32,
    volume_cal_db: f32,
    gain: Option<Entity<VolumeFader>>,
    fx: Entity<VolumeFader>,
    volume_cal: Option<Entity<VolumeFader>>,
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
                    .input_width(VOLUME_CAL_BOX_WIDTH)
                    .marks(&[0.0])
                    .sync_box(window, cx)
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
            gain_db: 0.0,
            fx_db: 0.0,
            volume_cal_db: 0.0,
            gain,
            fx,
            volume_cal,
            _subscriptions: subscriptions,
        }
    }

    fn stereo(&self, cx: &App) -> bool {
        self.pair.read(cx).volume().stereo
    }
}

impl Render for SettingsPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let stereo = self.stereo(cx);
        let category = self.category;
        let id = self.id.clone();
        let ref_names = category.reflevel_names();

        let mut body = div().flex().flex_col().gap_2();

        if category.has_48v() {
            body = body.child(
                Switch::new(SharedString::from(format!("{id}-48v")))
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
                Switch::new(SharedString::from(format!("{id}-hiz")))
                    .small()
                    .label("Instr. / hi-Z")
                    .checked(self.hi_z)
                    .on_change(cx.listener(|this, checked, _, cx| {
                        this.hi_z = *checked;
                        cx.notify();
                    })),
            );
        }
        if !ref_names.is_empty() {
            let row = div().flex().flex_col().gap_1().child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child("Reflevel"),
            );
            let mut buttons = div().flex().gap_1();
            for (index, name) in ref_names.iter().enumerate() {
                buttons = buttons.child(
                    Button::new(SharedString::from(format!("{id}-ref-{index}")))
                        .small()
                        .label(*name)
                        .selected(self.reflevel == index)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.reflevel = index;
                            cx.notify();
                        })),
                );
            }
            body = body.child(row.child(buttons));
        }
        if category.has_autoset() {
            body = body.child(
                Switch::new(SharedString::from(format!("{id}-autoset")))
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
                Switch::new(SharedString::from(format!("{id}-ms")))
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
            Switch::new(SharedString::from(format!("{id}-phase-l")))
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
                Switch::new(SharedString::from(format!("{id}-phase-r")))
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

        if category.has_output_trim() {
            body = body.child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child("Crossfeed"),
                    )
                    .child(
                        Button::new(SharedString::from(format!("{id}-xf-down")))
                            .small()
                            .label("−")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.crossfeed = (this.crossfeed - 1).max(0);
                                cx.notify();
                            })),
                    )
                    .child(div().text_xs().child(format!("{}", self.crossfeed)))
                    .child(
                        Button::new(SharedString::from(format!("{id}-xf-up")))
                            .small()
                            .label("+")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.crossfeed = (this.crossfeed + 1).min(10);
                                cx.notify();
                            })),
                    ),
            );
        }

        body
    }
}

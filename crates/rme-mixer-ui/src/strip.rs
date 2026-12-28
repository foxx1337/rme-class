//! Channel-strip shell for one UCX II category.

use gpui_kit::base::Selectable;
use gpui_kit::component::button::Button;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::Input;
use gpui_kit::component::ActiveTheme;
use gpui_kit::component::Sizable as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::balance::{BalanceControl, BALANCE_HEIGHT};
use crate::db::VolumeScale;
use crate::dynamics::DynamicsPanel;
use crate::eq::EqPanel;
use crate::fader::TRACK_HIT_WIDTH;
use crate::live::StripLive;
use crate::meter::{LevelMeter, MeterPair};
use crate::pair::{stereo_pair_name, VolumePair, VolumePairEvent, FADER_HEIGHT};
use crate::scale::{scaled, scaled_px, BUTTON_SM, GAP_1, GAP_2, INPUT_SM, TEXT_SM, TEXT_XS};
use crate::settings::SettingsPanel;
use crate::stereo::StereoVolume;

/// Shared strip size. Stereo and mono cards use the same width.
const STRIP_HEIGHT: Pixels = px(360.);
const STRIP_PAD: f32 = 8.0;
const STRIP_BORDER: f32 = 1.0;
const STRIP_GAP: f32 = 4.0;
const BALANCE_SLOT: Pixels = px(BALANCE_HEIGHT);
const METER_PAIR_WIDTH: Pixels = px(19.);
const POPOUT_BUTTON_WIDTH: Pixels = px(34.);
const STRIP_INNER_WIDTH: f32 = 19. + STRIP_GAP + TRACK_HIT_WIDTH + STRIP_GAP + 34.;
pub(crate) const STRIP_WIDTH: f32 = STRIP_INNER_WIDTH + STRIP_PAD * 2. + STRIP_BORDER * 2.;
const VOLUME_BOX_WIDTH: Pixels = px(60.);
const POPOUT_GAP: f32 = 8.0;
const SETTINGS_POPOUT_WIDTH: f32 = 180.0;
const DYNAMICS_POPOUT_WIDTH: f32 = 300.0;
const EQ_POPOUT_WIDTH: f32 = 360.0;

/// UCX II strip category. Flags follow `rme-ucxii` channel tables.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StripCategory {
    InputMicLine,
    InputInstLine,
    InputAnalog,
    InputDigital,
    Playback,
    OutputAnalog,
    OutputPhones,
    OutputDigital,
}

impl StripCategory {
    pub fn label(self) -> &'static str {
        match self {
            Self::InputMicLine => "Input Mic/Line",
            Self::InputInstLine => "Input Inst/Line",
            Self::InputAnalog => "Input Analog",
            Self::InputDigital => "Input digital",
            Self::Playback => "Playback",
            Self::OutputAnalog => "Output Analog",
            Self::OutputPhones => "Output Phones",
            Self::OutputDigital => "Output digital",
        }
    }

    pub fn has_submix(self) -> bool {
        matches!(
            self,
            Self::InputMicLine
                | Self::InputInstLine
                | Self::InputAnalog
                | Self::InputDigital
                | Self::Playback
        )
    }

    pub fn has_eq_dyn(self) -> bool {
        !matches!(self, Self::Playback)
    }

    pub fn is_output(self) -> bool {
        matches!(
            self,
            Self::OutputAnalog | Self::OutputPhones | Self::OutputDigital
        )
    }

    pub fn has_48v(self) -> bool {
        matches!(self, Self::InputMicLine)
    }

    pub fn has_hiz(self) -> bool {
        matches!(self, Self::InputInstLine)
    }

    pub fn has_autoset(self) -> bool {
        matches!(
            self,
            Self::InputMicLine | Self::InputInstLine | Self::InputAnalog
        )
    }

    pub fn gain_max_db(self) -> Option<f32> {
        match self {
            Self::InputMicLine => Some(75.0),
            Self::InputInstLine | Self::InputAnalog => Some(24.0),
            _ => None,
        }
    }

    pub fn reflevel_names(self) -> &'static [&'static str] {
        match self {
            Self::InputInstLine | Self::InputAnalog => &["+13", "+19"],
            Self::OutputAnalog => &["+4", "+13", "+19"],
            Self::OutputPhones => &["Low", "High"],
            _ => &[],
        }
    }

    pub fn has_ms(self) -> bool {
        !self.is_output()
    }

    pub fn has_lowcut(self) -> bool {
        !matches!(self, Self::Playback)
    }

    pub fn has_output_trim(self) -> bool {
        matches!(self, Self::OutputAnalog | Self::OutputPhones)
    }

    /// Mix width on hardware inputs and playbacks. Outputs have no width.
    pub fn has_mix_width(self) -> bool {
        !self.is_output()
    }

    pub fn for_input(index: usize) -> Self {
        match index {
            0 | 1 => Self::InputMicLine,
            2 | 3 => Self::InputInstLine,
            4..=7 => Self::InputAnalog,
            _ => Self::InputDigital,
        }
    }

    pub fn for_output(index: usize) -> Self {
        match index {
            0..=5 => Self::OutputAnalog,
            6 | 7 => Self::OutputPhones,
            _ => Self::OutputDigital,
        }
    }
}

/// Which enclosed pop-out is open beside a strip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PopoutKind {
    Settings,
    Eq,
    Dynamics,
}

impl PopoutKind {
    pub fn title(self) -> &'static str {
        match self {
            Self::Settings => "Settings",
            Self::Eq => "EQ",
            Self::Dynamics => "Dynamics",
        }
    }
}

/// Events from a [`ChannelStrip`].
#[derive(Clone, Debug)]
pub enum ChannelStripEvent {
    Selected,
    Mute(bool),
    Solo(bool),
    Popout(Option<PopoutKind>),
    Edited,
}

/// Per-strip chrome: mute, solo, selection, and pop-out panels.
struct StripChrome {
    settings: Entity<SettingsPanel>,
    eq: Option<Entity<EqPanel>>,
    dynamics: Option<Entity<DynamicsPanel>>,
    pan: Option<Entity<BalanceControl>>,
    mute: bool,
    solo: bool,
    selected: bool,
    popout: Option<PopoutKind>,
}

impl StripChrome {
    fn new(
        id: &str,
        category: StripCategory,
        pair: Entity<VolumePair>,
        window: &mut Window,
        cx: &mut App,
    ) -> Self {
        let settings =
            cx.new(|cx| SettingsPanel::new(format!("{id}-settings"), category, pair, window, cx));
        let eq = category
            .has_eq_dyn()
            .then(|| cx.new(|cx| EqPanel::new(format!("{id}-eq"), category, window, cx)));
        let dynamics = category
            .has_eq_dyn()
            .then(|| cx.new(|cx| DynamicsPanel::new(format!("{id}-dyn"), window, cx)));
        let pan = category
            .is_output()
            .then(|| cx.new(|cx| BalanceControl::new(format!("{id}-pan"), 0, cx).label("Pan")));
        Self {
            settings,
            eq,
            dynamics,
            pan,
            mute: false,
            solo: false,
            selected: false,
            popout: None,
        }
    }
}

/// One category pair: a joined stereo strip, or two independent mono strips.
pub struct ChannelStrip {
    id: SharedString,
    category: StripCategory,
    left_name: SharedString,
    right_name: SharedString,
    pair: Entity<VolumePair>,
    stereo: StripChrome,
    left: StripChrome,
    right: StripChrome,
    applying: bool,
    applying_scale: bool,
    ui_scale: f32,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<ChannelStripEvent> for ChannelStrip {}

impl ChannelStrip {
    pub fn new(
        id: impl Into<SharedString>,
        category: StripCategory,
        left_name: impl Into<SharedString>,
        right_name: impl Into<SharedString>,
        stereo: bool,
        left_db: f32,
        right_db: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let id = id.into();
        let left_name = left_name.into();
        let right_name = right_name.into();
        let pair = cx.new(|cx| {
            VolumePair::new(
                format!("{id}-pair"),
                left_name.clone(),
                right_name.clone(),
                StereoVolume::new(VolumeScale::mixer(), stereo, left_db, right_db),
                window,
                cx,
            )
            .chrome(false)
        });
        let stereo_chrome =
            StripChrome::new(&format!("{id}-stereo"), category, pair.clone(), window, cx);
        let left = StripChrome::new(&format!("{id}-left"), category, pair.clone(), window, cx);
        let right = StripChrome::new(&format!("{id}-right"), category, pair.clone(), window, cx);
        let mut subscriptions = vec![
            cx.observe(&pair, |this, _, cx| {
                if !this.applying_scale {
                    cx.notify();
                }
            }),
            cx.subscribe(&pair, |this, _, _: &VolumePairEvent, cx| {
                this.emit_edited(cx);
            }),
        ];
        for chrome in [&stereo_chrome, &left, &right] {
            subscriptions.push(cx.observe(&chrome.settings, |this, _, cx| {
                if !this.applying_scale {
                    this.emit_edited(cx);
                }
            }));
            if let Some(eq) = &chrome.eq {
                subscriptions.push(cx.observe(eq, |this, _, cx| {
                    if !this.applying_scale {
                        this.emit_edited(cx);
                    }
                }));
            }
            if let Some(dynamics) = &chrome.dynamics {
                subscriptions.push(cx.observe(dynamics, |this, _, cx| {
                    if !this.applying_scale {
                        this.emit_edited(cx);
                    }
                }));
            }
            if let Some(pan) = &chrome.pan {
                subscriptions.push(cx.observe(pan, |this, _, cx| {
                    if !this.applying_scale {
                        this.emit_edited(cx);
                    }
                }));
            }
        }
        Self {
            id,
            category,
            left_name,
            right_name,
            pair,
            stereo: stereo_chrome,
            left,
            right,
            applying: false,
            applying_scale: false,
            ui_scale: 1.0,
            _subscriptions: subscriptions,
        }
    }

    fn emit_edited(&mut self, cx: &mut Context<Self>) {
        if !self.applying {
            cx.emit(ChannelStripEvent::Edited);
        }
        cx.notify();
    }

    pub fn set_submix_stereo(&mut self, stereo: bool, cx: &mut Context<Self>) {
        for chrome in [&self.stereo, &self.left, &self.right] {
            chrome
                .settings
                .update(cx, |panel, cx| panel.set_submix_stereo(stereo, cx));
        }
    }

    pub fn set_ui_scale(&mut self, scale: f32, cx: &mut Context<Self>) {
        if (self.ui_scale - scale).abs() <= f32::EPSILON {
            return;
        }
        self.ui_scale = scale;
        // Child notifies are observed after this update. Keep the flag until
        // those observers run so a scale pass is not treated as an edit.
        self.applying_scale = true;
        self.pair
            .update(cx, |pair, cx| pair.set_ui_scale(scale, cx));
        for chrome in [&self.stereo, &self.left, &self.right] {
            chrome
                .settings
                .update(cx, |panel, cx| panel.set_ui_scale(scale, cx));
            if let Some(eq) = &chrome.eq {
                eq.update(cx, |panel, cx| panel.set_ui_scale(scale, cx));
            }
            if let Some(dynamics) = &chrome.dynamics {
                dynamics.update(cx, |panel, cx| panel.set_ui_scale(scale, cx));
            }
            if let Some(pan) = &chrome.pan {
                pan.update(cx, |control, cx| control.set_ui_scale(scale, cx));
            }
        }
        cx.notify();
        let entity = cx.entity().downgrade();
        cx.defer(move |cx| {
            let _ = entity.update(cx, |this, _| {
                this.applying_scale = false;
            });
        });
    }

    pub fn set_names(
        &mut self,
        left: impl Into<SharedString>,
        right: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) {
        self.left_name = left.into();
        self.right_name = right.into();
        cx.notify();
    }

    /// Width of this pair at `scale`, including split cards and an open pop-out.
    pub fn layout_width(&self, scale: f32, cx: &App) -> f32 {
        let stereo = self.pair.read(cx).volume().stereo;
        if stereo {
            card_width(scale, self.stereo.popout)
        } else {
            card_width(scale, self.left.popout)
                + POPOUT_GAP * scale
                + card_width(scale, self.right.popout)
        }
    }

    pub fn dynamics_open(&self) -> bool {
        self.stereo.popout == Some(PopoutKind::Dynamics)
            || self.left.popout == Some(PopoutKind::Dynamics)
            || self.right.popout == Some(PopoutKind::Dynamics)
    }

    pub fn fader_dragging(&self, cx: &App) -> bool {
        let pair = self.pair.read(cx);
        if pair.volume_dragging(cx) || pair.balance().read(cx).is_dragging() {
            return true;
        }
        for chrome in [&self.stereo, &self.left, &self.right] {
            if chrome
                .pan
                .as_ref()
                .is_some_and(|pan| pan.read(cx).is_dragging())
                || chrome.settings.read(cx).slider_dragging(cx)
                || chrome
                    .eq
                    .as_ref()
                    .is_some_and(|eq| eq.read(cx).slider_dragging(cx))
                || chrome
                    .dynamics
                    .as_ref()
                    .is_some_and(|panel| panel.read(cx).slider_dragging())
            {
                return true;
            }
        }
        false
    }

    /// Keep live values for every slider that is still being dragged.
    pub fn keep_dragged_sliders(&self, live: &mut StripLive, current: &StripLive, cx: &App) {
        let pair = self.pair.read(cx);
        if pair.volume().stereo {
            if pair.linked_fader().read(cx).is_dragging() {
                live.left_db = current.left_db;
                live.right_db = current.right_db;
            }
        } else {
            if pair.left_fader().read(cx).is_dragging() {
                live.left_db = current.left_db;
            }
            if pair.right_fader().read(cx).is_dragging() {
                live.right_db = current.right_db;
            }
        }
        if pair.balance().read(cx).is_dragging() {
            live.balance = current.balance;
        }
        if self
            .stereo
            .pan
            .as_ref()
            .is_some_and(|pan| pan.read(cx).is_dragging())
        {
            live.pan_l = current.pan_l;
        }
        if self
            .left
            .pan
            .as_ref()
            .is_some_and(|pan| pan.read(cx).is_dragging())
        {
            live.pan_l = current.pan_l;
        }
        if self
            .right
            .pan
            .as_ref()
            .is_some_and(|pan| pan.read(cx).is_dragging())
        {
            live.pan_r = current.pan_r;
        }
        self.stereo.settings.read(cx).keep_dragged(
            &mut live.settings_stereo,
            &current.settings_stereo,
            cx,
        );
        self.left
            .settings
            .read(cx)
            .keep_dragged(&mut live.settings_l, &current.settings_l, cx);
        self.right
            .settings
            .read(cx)
            .keep_dragged(&mut live.settings_r, &current.settings_r, cx);
        if let Some(eq) = &self.stereo.eq {
            eq.read(cx)
                .keep_dragged(&mut live.eq_stereo, &current.eq_stereo, cx);
        }
        if let Some(eq) = &self.left.eq {
            eq.read(cx).keep_dragged(&mut live.eq_l, &current.eq_l, cx);
        }
        if let Some(eq) = &self.right.eq {
            eq.read(cx).keep_dragged(&mut live.eq_r, &current.eq_r, cx);
        }
        if let Some(panel) = &self.stereo.dynamics {
            panel
                .read(cx)
                .keep_dragged(&mut live.dynamics_stereo, &current.dynamics_stereo);
        }
        if let Some(panel) = &self.left.dynamics {
            panel
                .read(cx)
                .keep_dragged(&mut live.dynamics_l, &current.dynamics_l);
        }
        if let Some(panel) = &self.right.dynamics {
            panel
                .read(cx)
                .keep_dragged(&mut live.dynamics_r, &current.dynamics_r);
        }
    }

    pub fn live(&self, cx: &App) -> StripLive {
        let volume = self.pair.read(cx).volume();
        let (peak_l, peak_r) = self.pair.read(cx).peaks();
        StripLive {
            stereo: volume.stereo,
            mute_l: if volume.stereo {
                self.stereo.mute
            } else {
                self.left.mute
            },
            mute_r: if volume.stereo {
                self.stereo.mute
            } else {
                self.right.mute
            },
            solo_l: if volume.stereo {
                self.stereo.solo
            } else {
                self.left.solo
            },
            solo_r: if volume.stereo {
                self.stereo.solo
            } else {
                self.right.solo
            },
            left_db: volume.left_db(),
            right_db: volume.right_db(),
            balance: self.pair.read(cx).balance().read(cx).value(),
            pan_l: if volume.stereo {
                self.stereo
                    .pan
                    .as_ref()
                    .map(|pan| pan.read(cx).value())
                    .unwrap_or(0)
            } else {
                self.left
                    .pan
                    .as_ref()
                    .map(|pan| pan.read(cx).value())
                    .unwrap_or(0)
            },
            pan_r: self
                .right
                .pan
                .as_ref()
                .map(|pan| pan.read(cx).value())
                .unwrap_or(0),
            peak_l,
            peak_r,
            settings_stereo: self.stereo.settings.read(cx).values(),
            settings_l: self.left.settings.read(cx).values(),
            settings_r: self.right.settings.read(cx).values(),
            eq_stereo: self
                .stereo
                .eq
                .as_ref()
                .map(|eq| eq.read(cx).values())
                .unwrap_or_default(),
            eq_l: self
                .left
                .eq
                .as_ref()
                .map(|eq| eq.read(cx).values())
                .unwrap_or_default(),
            eq_r: self
                .right
                .eq
                .as_ref()
                .map(|eq| eq.read(cx).values())
                .unwrap_or_default(),
            dynamics_stereo: self
                .stereo
                .dynamics
                .as_ref()
                .map(|panel| panel.read(cx).values())
                .unwrap_or_default(),
            dynamics_l: self
                .left
                .dynamics
                .as_ref()
                .map(|panel| panel.read(cx).values())
                .unwrap_or_default(),
            dynamics_r: self
                .right
                .dynamics
                .as_ref()
                .map(|panel| panel.read(cx).values())
                .unwrap_or_default(),
        }
    }

    pub fn apply_live(&mut self, live: &StripLive, window: &mut Window, cx: &mut Context<Self>) {
        self.applying = true;
        self.pair.update(cx, |pair, cx| {
            pair.apply_levels(
                live.stereo,
                live.left_db,
                live.right_db,
                live.balance,
                window,
                cx,
            );
        });
        self.stereo.mute = live.mute_l;
        self.left.mute = live.mute_l;
        self.right.mute = live.mute_r;
        self.stereo.solo = live.solo_l;
        self.left.solo = live.solo_l;
        self.right.solo = live.solo_r;
        if let Some(pan) = &self.stereo.pan {
            pan.update(cx, |control, cx| control.set_value(live.pan_l, cx));
        }
        if let Some(pan) = &self.left.pan {
            pan.update(cx, |control, cx| control.set_value(live.pan_l, cx));
        }
        if let Some(pan) = &self.right.pan {
            pan.update(cx, |control, cx| control.set_value(live.pan_r, cx));
        }
        self.stereo.settings.update(cx, |panel, cx| {
            panel.apply(live.settings_stereo.clone(), window, cx);
        });
        self.left.settings.update(cx, |panel, cx| {
            panel.apply(live.settings_l.clone(), window, cx);
        });
        self.right.settings.update(cx, |panel, cx| {
            panel.apply(live.settings_r.clone(), window, cx);
        });
        if let Some(eq) = &self.stereo.eq {
            eq.update(cx, |panel, cx| {
                panel.apply(live.eq_stereo.clone(), window, cx)
            });
        }
        if let Some(eq) = &self.left.eq {
            eq.update(cx, |panel, cx| panel.apply(live.eq_l.clone(), window, cx));
        }
        if let Some(eq) = &self.right.eq {
            eq.update(cx, |panel, cx| panel.apply(live.eq_r.clone(), window, cx));
        }
        if let Some(panel) = &self.stereo.dynamics {
            panel.update(cx, |panel, cx| {
                panel.apply(live.dynamics_stereo.clone(), window, cx);
            });
        }
        if let Some(panel) = &self.left.dynamics {
            panel.update(cx, |panel, cx| {
                panel.apply(live.dynamics_l.clone(), window, cx);
            });
        }
        if let Some(panel) = &self.right.dynamics {
            panel.update(cx, |panel, cx| {
                panel.apply(live.dynamics_r.clone(), window, cx);
            });
        }
        self.set_peaks(live.peak_l, live.peak_r, cx);
        self.applying = false;
        cx.notify();
    }

    pub fn set_peaks(&mut self, left_db: f32, right_db: f32, cx: &mut Context<Self>) {
        self.pair
            .update(cx, |pair, cx| pair.set_peaks(left_db, right_db, cx));
    }

    pub fn set_selected(&mut self, selected: bool, cx: &mut Context<Self>) {
        self.stereo.selected = selected;
        self.left.selected = selected;
        self.right.selected = selected;
        cx.notify();
    }

    fn chrome_mut(&mut self, side: StripSide) -> &mut StripChrome {
        match side {
            StripSide::Stereo => &mut self.stereo,
            StripSide::Left => &mut self.left,
            StripSide::Right => &mut self.right,
        }
    }
}

#[derive(Clone, Copy)]
enum StripSide {
    Stereo,
    Left,
    Right,
}

impl ChannelStrip {
    fn render_strip(&mut self, side: StripSide, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let scale = self.ui_scale;
        let category = self.category;
        let pair = self.pair.read(cx);
        let (peak_l, peak_r) = pair.peaks();
        let left_fader = pair.left_fader();
        let right_fader = pair.right_fader();
        let linked_fader = pair.linked_fader();
        let balance = pair.balance();
        let active_fader = match side {
            StripSide::Stereo => linked_fader.clone(),
            StripSide::Left => left_fader.clone(),
            StripSide::Right => right_fader.clone(),
        };
        let volume_input = active_fader.read(cx).input();
        let (card_id, title, chrome_snapshot) = match side {
            StripSide::Stereo => (
                format!("{}-stereo", self.id),
                stereo_pair_name(&self.left_name, &self.right_name),
                (
                    self.stereo.mute,
                    self.stereo.solo,
                    self.stereo.selected,
                    self.stereo.popout,
                    self.stereo.settings.clone(),
                    self.stereo.eq.clone(),
                    self.stereo.dynamics.clone(),
                    self.stereo.pan.clone(),
                ),
            ),
            StripSide::Left => (
                format!("{}-left", self.id),
                self.left_name.to_string(),
                (
                    self.left.mute,
                    self.left.solo,
                    self.left.selected,
                    self.left.popout,
                    self.left.settings.clone(),
                    self.left.eq.clone(),
                    self.left.dynamics.clone(),
                    self.left.pan.clone(),
                ),
            ),
            StripSide::Right => (
                format!("{}-right", self.id),
                self.right_name.to_string(),
                (
                    self.right.mute,
                    self.right.solo,
                    self.right.selected,
                    self.right.popout,
                    self.right.settings.clone(),
                    self.right.eq.clone(),
                    self.right.dynamics.clone(),
                    self.right.pan.clone(),
                ),
            ),
        };
        let (mute, solo, selected, popout, settings, eq, dynamics, pan) = chrome_snapshot;

        let popout_buttons = div()
            .flex()
            .flex_col()
            .gap(scaled(GAP_1, scale))
            .child(
                Button::new(SharedString::from(format!("{card_id}-settings")))
                    .small()
                    .compact()
                    .h(scaled(BUTTON_SM, scale))
                    .text_size(scaled(TEXT_SM, scale))
                    .w(scaled_px(POPOUT_BUTTON_WIDTH, scale))
                    .label("⚙")
                    .tooltip("Settings")
                    .selected(popout == Some(PopoutKind::Settings))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.toggle_popout(side, PopoutKind::Settings, cx);
                    })),
            )
            .when(category.has_eq_dyn(), |this| {
                this.child(
                    Button::new(SharedString::from(format!("{card_id}-eq")))
                        .small()
                        .compact()
                        .h(scaled(BUTTON_SM, scale))
                        .text_size(scaled(TEXT_SM, scale))
                        .w(scaled_px(POPOUT_BUTTON_WIDTH, scale))
                        .label("EQ")
                        .tooltip("Equalizer")
                        .selected(popout == Some(PopoutKind::Eq))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.toggle_popout(side, PopoutKind::Eq, cx);
                        })),
                )
                .child(
                    Button::new(SharedString::from(format!("{card_id}-dyn")))
                        .small()
                        .compact()
                        .h(scaled(BUTTON_SM, scale))
                        .text_size(scaled(TEXT_SM, scale))
                        .w(scaled_px(POPOUT_BUTTON_WIDTH, scale))
                        .label("D")
                        .tooltip("Dynamics")
                        .selected(popout == Some(PopoutKind::Dynamics))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.toggle_popout(side, PopoutKind::Dynamics, cx);
                        })),
                )
            });

        let (stereo_checked, meters, fader) = match side {
            StripSide::Stereo => (
                true,
                div()
                    .w(scaled_px(METER_PAIR_WIDTH, scale))
                    .child(
                        MeterPair::new(format!("{card_id}-meters"), peak_l, peak_r)
                            .height(FADER_HEIGHT)
                            .ui_scale(scale),
                    )
                    .into_any_element(),
                linked_fader,
            ),
            StripSide::Left => (
                false,
                div()
                    .w(scaled_px(METER_PAIR_WIDTH, scale))
                    .flex()
                    .justify_end()
                    .child(
                        LevelMeter::new(format!("{card_id}-meter"), peak_l)
                            .height(FADER_HEIGHT)
                            .ui_scale(scale),
                    )
                    .into_any_element(),
                left_fader,
            ),
            StripSide::Right => (
                false,
                div()
                    .w(scaled_px(METER_PAIR_WIDTH, scale))
                    .flex()
                    .justify_end()
                    .child(
                        LevelMeter::new(format!("{card_id}-meter"), peak_r)
                            .height(FADER_HEIGHT)
                            .ui_scale(scale),
                    )
                    .into_any_element(),
                right_fader,
            ),
        };
        let faders = div()
            .flex()
            .flex_col()
            .w_full()
            .gap(scaled(GAP_1, scale))
            .child(
                Checkbox::new(SharedString::from(format!("{card_id}-stereo")))
                    .small()
                    .gap(scaled(GAP_2, scale))
                    .text_size(scaled(TEXT_SM, scale))
                    .label("Stereo")
                    .checked(stereo_checked)
                    .on_change(cx.listener(move |this, checked: &bool, window, cx| {
                        if *checked != stereo_checked {
                            this.pair.update(cx, |pair, cx| {
                                pair.set_stereo(*checked, window, cx);
                            });
                        }
                    })),
            )
            .child(if let Some(pan) = pan {
                pan.into_any_element()
            } else if stereo_checked {
                balance.into_any_element()
            } else {
                div().h(scaled_px(BALANCE_SLOT, scale)).into_any_element()
            })
            .child(
                div()
                    .flex()
                    .items_end()
                    .gap(scaled(GAP_1, scale))
                    .w_full()
                    .child(meters)
                    .child(fader)
                    .child(popout_buttons),
            );

        let strip = div()
            .id(SharedString::from(format!("{card_id}-card")))
            .flex()
            .flex_col()
            .gap(scaled(GAP_1, scale))
            .p(scaled(STRIP_PAD, scale))
            .w(scaled(STRIP_WIDTH, scale))
            .min_w(scaled(STRIP_WIDTH, scale))
            .max_w(scaled(STRIP_WIDTH, scale))
            .h(scaled_px(STRIP_HEIGHT, scale))
            .overflow_hidden()
            .rounded_md()
            .border_1()
            .border_color(if selected { theme.ring } else { theme.border })
            .bg(theme.background)
            .when(mute, |this| this.opacity(0.55))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    this.chrome_mut(side).selected = true;
                    cx.emit(ChannelStripEvent::Selected);
                    cx.notify();
                }),
            )
            .child(
                div()
                    .text_size(scaled(TEXT_XS, scale))
                    .whitespace_nowrap()
                    .text_color(theme.muted_foreground)
                    .child(category.label()),
            )
            .child(
                div()
                    .text_size(scaled(TEXT_SM, scale))
                    .whitespace_nowrap()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.foreground)
                    .child(title),
            )
            .child(
                div()
                    .flex()
                    .gap(scaled(GAP_1, scale))
                    .child(
                        Button::new(SharedString::from(format!("{card_id}-mute")))
                            .small()
                            .h(scaled(BUTTON_SM, scale))
                            .text_size(scaled(TEXT_SM, scale))
                            .label("M")
                            .tooltip("Mute")
                            .selected(mute)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let chrome = this.chrome_mut(side);
                                chrome.mute = !chrome.mute;
                                cx.emit(ChannelStripEvent::Mute(chrome.mute));
                                cx.emit(ChannelStripEvent::Edited);
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new(SharedString::from(format!("{card_id}-solo")))
                            .small()
                            .h(scaled(BUTTON_SM, scale))
                            .text_size(scaled(TEXT_SM, scale))
                            .label("S")
                            .tooltip("Solo")
                            .selected(solo)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let chrome = this.chrome_mut(side);
                                chrome.solo = !chrome.solo;
                                cx.emit(ChannelStripEvent::Solo(chrome.solo));
                                cx.emit(ChannelStripEvent::Edited);
                                cx.notify();
                            })),
                    ),
            )
            .child(faders)
            .child(
                div()
                    .id(SharedString::from(format!("{card_id}-box-wheel")))
                    .w(scaled_px(VOLUME_BOX_WIDTH, scale))
                    .on_scroll({
                        let fader = active_fader.clone();
                        move |event, window, cx| {
                            fader.update(cx, |fader, cx| {
                                fader.handle_scroll(event, window, cx);
                            });
                        }
                    })
                    .child(
                        Input::new(&volume_input)
                            .small()
                            .h(scaled(INPUT_SM, scale))
                            .text_size(scaled(TEXT_SM, scale)),
                    ),
            );

        let panel = popout.map(|kind| {
            let mut body = div()
                .id(SharedString::from(format!("{card_id}-popout")))
                .flex()
                .flex_col()
                .gap(scaled(GAP_1, scale))
                .p(scaled(STRIP_PAD, scale))
                .rounded_md()
                .border_1()
                .border_color(theme.border)
                .bg(theme.background)
                .min_w(scaled(popout_width(kind), scale))
                .h(scaled_px(STRIP_HEIGHT, scale))
                .overflow_y_scroll()
                .when(
                    kind != PopoutKind::Eq && kind != PopoutKind::Dynamics,
                    |this| {
                        this.child(
                            div()
                                .text_size(scaled(TEXT_SM, scale))
                                .whitespace_nowrap()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(kind.title()),
                        )
                        .child(
                            div()
                                .text_size(scaled(TEXT_XS, scale))
                                .whitespace_nowrap()
                                .text_color(theme.muted_foreground)
                                .child(category.label()),
                        )
                    },
                );
            if kind == PopoutKind::Settings {
                body = body.child(settings);
            } else if kind == PopoutKind::Eq {
                if let Some(eq) = eq {
                    body = body.child(eq);
                }
            } else if let Some(dynamics) = dynamics {
                body = body.child(dynamics);
            }
            body
        });

        div()
            .flex()
            .items_start()
            .gap(scaled(POPOUT_GAP, scale))
            .child(strip)
            .when_some(panel, |this, panel| this.child(panel))
    }

    fn toggle_popout(&mut self, side: StripSide, kind: PopoutKind, cx: &mut Context<Self>) {
        let chrome = self.chrome_mut(side);
        chrome.popout = if chrome.popout == Some(kind) {
            None
        } else {
            Some(kind)
        };
        cx.emit(ChannelStripEvent::Popout(chrome.popout));
        cx.emit(ChannelStripEvent::Edited);
        cx.notify();
    }
}

fn popout_width(kind: PopoutKind) -> f32 {
    match kind {
        PopoutKind::Eq => EQ_POPOUT_WIDTH,
        PopoutKind::Dynamics => DYNAMICS_POPOUT_WIDTH,
        PopoutKind::Settings => SETTINGS_POPOUT_WIDTH,
    }
}

fn card_width(scale: f32, popout: Option<PopoutKind>) -> f32 {
    let mut width = STRIP_WIDTH * scale;
    if let Some(kind) = popout {
        width += POPOUT_GAP * scale + popout_width(kind) * scale;
    }
    width
}

impl Render for ChannelStrip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.pair.read(cx).volume().stereo {
            self.render_strip(StripSide::Stereo, cx).into_any_element()
        } else {
            div()
                .flex()
                .items_start()
                .gap(scaled(POPOUT_GAP, self.ui_scale))
                .child(self.render_strip(StripSide::Left, cx))
                .child(self.render_strip(StripSide::Right, cx))
                .into_any_element()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::StripCategory;

    #[test]
    fn playback_has_no_eq_dyn_outputs_have_no_submix() {
        assert!(!StripCategory::Playback.has_eq_dyn());
        assert!(StripCategory::Playback.has_submix());
        assert!(StripCategory::InputMicLine.has_eq_dyn());
        assert!(!StripCategory::OutputAnalog.has_submix());
        assert!(StripCategory::OutputPhones.has_eq_dyn());
    }

    #[test]
    fn settings_flags_follow_ucxii_categories() {
        assert!(StripCategory::InputMicLine.has_48v());
        assert_eq!(StripCategory::InputMicLine.gain_max_db(), Some(75.0));
        assert!(StripCategory::InputInstLine.has_hiz());
        assert_eq!(StripCategory::InputAnalog.gain_max_db(), Some(24.0));
        assert_eq!(StripCategory::InputDigital.gain_max_db(), None);
        assert!(!StripCategory::Playback.has_lowcut());
        assert_eq!(
            StripCategory::OutputPhones.reflevel_names(),
            &["Low", "High"]
        );
        assert!(StripCategory::OutputAnalog.has_output_trim());
        assert!(!StripCategory::OutputDigital.has_ms());
        assert!(StripCategory::OutputAnalog.is_output());
        assert!(StripCategory::OutputPhones.is_output());
        assert!(StripCategory::OutputDigital.is_output());
        assert!(!StripCategory::Playback.is_output());
        assert!(StripCategory::InputMicLine.has_mix_width());
        assert!(StripCategory::Playback.has_mix_width());
        assert!(!StripCategory::OutputAnalog.has_mix_width());
        assert_eq!(
            StripCategory::OutputAnalog.reflevel_names(),
            &["+4", "+13", "+19"]
        );
        assert!(!StripCategory::OutputDigital.has_output_trim());
    }
}

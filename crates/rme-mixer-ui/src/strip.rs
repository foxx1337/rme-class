//! Channel-strip shell for one UCX II category.

use gpui_kit::base::Selectable;
use gpui_kit::component::button::Button;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::Input;
use gpui_kit::component::ActiveTheme;
use gpui_kit::component::Disableable as _;
use gpui_kit::component::Sizable as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::balance::{BalanceControl, BALANCE_HEIGHT};
use crate::bind::RoomEqChannelLive;
use crate::db::VolumeScale;
use crate::dynamics::DynamicsPanel;
use crate::eq::EqPanel;
use crate::fader::TRACK_HIT_WIDTH;
use crate::live::{DynamicsValues, EqValues, SettingsValues, StripLive};
use crate::meter::{LevelMeter, MeterPair};
use crate::pair::{stereo_pair_name, VolumePair, VolumePairEvent, FADER_HEIGHT};
use crate::room_eq::RoomEqPanel;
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
const ROOM_EQ_POPOUT_WIDTH: f32 = 700.0;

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

    pub fn has_room_eq(self) -> bool {
        self.is_output()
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
    RoomEq,
}

impl PopoutKind {
    pub fn title(self) -> &'static str {
        match self {
            Self::Settings => "Settings",
            Self::Eq => "EQ",
            Self::Dynamics => "Dynamics",
            Self::RoomEq => "Room EQ",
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
    id: SharedString,
    settings: Option<Entity<SettingsPanel>>,
    eq: Option<Entity<EqPanel>>,
    dynamics: Option<Entity<DynamicsPanel>>,
    room_eq: Option<Entity<RoomEqPanel>>,
    pan: Option<Entity<BalanceControl>>,
    settings_values: SettingsValues,
    eq_values: EqValues,
    dynamics_values: DynamicsValues,
    room_eq_values: RoomEqChannelLive,
    submix_stereo: bool,
    mute: bool,
    solo: bool,
    selected: bool,
    popout: Option<PopoutKind>,
}

impl StripChrome {
    fn new(id: &str, category: StripCategory, cx: &mut App) -> Self {
        let pan = category
            .is_output()
            .then(|| cx.new(|cx| BalanceControl::new(format!("{id}-pan"), 0, cx).label("Pan")));
        Self {
            id: id.to_string().into(),
            settings: None,
            eq: None,
            dynamics: None,
            room_eq: None,
            pan,
            settings_values: SettingsValues::default(),
            eq_values: EqValues::default(),
            dynamics_values: DynamicsValues::default(),
            room_eq_values: RoomEqChannelLive::default(),
            submix_stereo: true,
            mute: false,
            solo: false,
            selected: false,
            popout: None,
        }
    }

    fn settings_values(&self, cx: &App) -> SettingsValues {
        self.settings
            .as_ref()
            .map(|panel| panel.read(cx).values())
            .unwrap_or_else(|| self.settings_values.clone())
    }

    fn eq_values(&self, cx: &App) -> EqValues {
        self.eq
            .as_ref()
            .map(|panel| panel.read(cx).values())
            .unwrap_or_else(|| self.eq_values.clone())
    }

    fn dynamics_values(&self, cx: &App) -> DynamicsValues {
        self.dynamics
            .as_ref()
            .map(|panel| panel.read(cx).values())
            .unwrap_or_else(|| self.dynamics_values.clone())
    }

    fn room_eq_values(&self, cx: &App) -> RoomEqChannelLive {
        self.room_eq
            .as_ref()
            .map(|panel| panel.read(cx).values())
            .unwrap_or_else(|| self.room_eq_values.clone())
    }
}

#[derive(Clone)]
struct CardIds {
    card: SharedString,
    settings: SharedString,
    eq: SharedString,
    dynamics: SharedString,
    room_eq: SharedString,
    meters: SharedString,
    meter: SharedString,
    stereo: SharedString,
    mute: SharedString,
    solo: SharedString,
    box_wheel: SharedString,
    popout: SharedString,
}

impl CardIds {
    fn new(card_id: &str) -> Self {
        Self {
            card: format!("{card_id}-card").into(),
            settings: format!("{card_id}-settings").into(),
            eq: format!("{card_id}-eq").into(),
            dynamics: format!("{card_id}-dyn").into(),
            room_eq: format!("{card_id}-roomeq").into(),
            meters: format!("{card_id}-meters").into(),
            meter: format!("{card_id}-meter").into(),
            stereo: format!("{card_id}-stereo").into(),
            mute: format!("{card_id}-mute").into(),
            solo: format!("{card_id}-solo").into(),
            box_wheel: format!("{card_id}-box-wheel").into(),
            popout: format!("{card_id}-popout").into(),
        }
    }
}

/// One category pair: a joined stereo strip, or two independent mono strips.
pub struct ChannelStrip {
    category: StripCategory,
    left_name: SharedString,
    right_name: SharedString,
    pair: Entity<VolumePair>,
    stereo: StripChrome,
    left: StripChrome,
    right: StripChrome,
    stereo_ids: CardIds,
    left_ids: CardIds,
    right_ids: CardIds,
    applying: bool,
    applying_scale: bool,
    interactive: bool,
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
        let stereo_chrome = StripChrome::new(&format!("{id}-stereo"), category, cx);
        let left = StripChrome::new(&format!("{id}-left"), category, cx);
        let right = StripChrome::new(&format!("{id}-right"), category, cx);
        let stereo_ids = CardIds::new(&format!("{id}-stereo"));
        let left_ids = CardIds::new(&format!("{id}-left"));
        let right_ids = CardIds::new(&format!("{id}-right"));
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
            if let Some(pan) = &chrome.pan {
                subscriptions.push(cx.observe(pan, |this, _, cx| {
                    if !this.applying_scale {
                        this.emit_edited(cx);
                    }
                }));
            }
        }
        Self {
            category,
            left_name,
            right_name,
            pair,
            stereo: stereo_chrome,
            left,
            right,
            stereo_ids,
            left_ids,
            right_ids,
            applying: false,
            applying_scale: false,
            interactive: true,
            ui_scale: 1.0,
            _subscriptions: subscriptions,
        }
    }

    fn emit_edited(&mut self, cx: &mut Context<Self>) {
        if !self.applying && self.interactive {
            cx.emit(ChannelStripEvent::Edited);
        }
        cx.notify();
    }

    pub fn set_interactive(&mut self, interactive: bool, cx: &mut Context<Self>) {
        if self.interactive == interactive {
            return;
        }
        self.interactive = interactive;
        self.pair
            .update(cx, |pair, cx| pair.set_disabled(!interactive, cx));
        cx.notify();
    }

    pub fn set_submix_stereo(&mut self, stereo: bool, cx: &mut Context<Self>) {
        for chrome in [&mut self.stereo, &mut self.left, &mut self.right] {
            if chrome.submix_stereo == stereo {
                continue;
            }
            chrome.submix_stereo = stereo;
            if let Some(settings) = &chrome.settings {
                settings.update(cx, |panel, cx| panel.set_submix_stereo(stereo, cx));
            }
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
            if chrome.popout == Some(PopoutKind::Settings) {
                if let Some(settings) = &chrome.settings {
                    settings.update(cx, |panel, cx| panel.set_ui_scale(scale, cx));
                }
            }
            if chrome.popout == Some(PopoutKind::Eq) {
                if let Some(eq) = &chrome.eq {
                    eq.update(cx, |panel, cx| panel.set_ui_scale(scale, cx));
                }
            }
            if chrome.popout == Some(PopoutKind::Dynamics) {
                if let Some(dynamics) = &chrome.dynamics {
                    dynamics.update(cx, |panel, cx| panel.set_ui_scale(scale, cx));
                }
            }
            if chrome.popout == Some(PopoutKind::RoomEq) {
                if let Some(room_eq) = &chrome.room_eq {
                    room_eq.update(cx, |panel, cx| panel.set_ui_scale(scale, cx));
                }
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
        let left = left.into();
        let right = right.into();
        if self.left_name == left && self.right_name == right {
            return;
        }
        self.left_name = left;
        self.right_name = right;
        cx.notify();
    }

    /// Stereo flag and open pop-outs, used to cache the fitted strip scale.
    pub fn layout_key(&self, cx: &App) -> (bool, [Option<PopoutKind>; 3]) {
        (
            self.pair.read(cx).volume().stereo,
            [self.stereo.popout, self.left.popout, self.right.popout],
        )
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
                || chrome
                    .settings
                    .as_ref()
                    .is_some_and(|settings| settings.read(cx).slider_dragging(cx))
                || chrome
                    .eq
                    .as_ref()
                    .is_some_and(|eq| eq.read(cx).slider_dragging(cx))
                || chrome
                    .dynamics
                    .as_ref()
                    .is_some_and(|panel| panel.read(cx).slider_dragging())
                || chrome
                    .room_eq
                    .as_ref()
                    .is_some_and(|panel| panel.read(cx).slider_dragging(cx))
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
        if let Some(settings) = &self.stereo.settings {
            settings
                .read(cx)
                .keep_dragged(&mut live.settings_stereo, &current.settings_stereo, cx);
        }
        if let Some(settings) = &self.left.settings {
            settings
                .read(cx)
                .keep_dragged(&mut live.settings_l, &current.settings_l, cx);
        }
        if let Some(settings) = &self.right.settings {
            settings
                .read(cx)
                .keep_dragged(&mut live.settings_r, &current.settings_r, cx);
        }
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

    pub fn room_eq_channels(
        &self,
        cx: &App,
    ) -> (RoomEqChannelLive, RoomEqChannelLive, RoomEqChannelLive) {
        (
            self.stereo.room_eq_values(cx),
            self.left.room_eq_values(cx),
            self.right.room_eq_values(cx),
        )
    }

    pub fn keep_dragged_room_eq(
        &self,
        stereo: &mut RoomEqChannelLive,
        left: &mut RoomEqChannelLive,
        right: &mut RoomEqChannelLive,
        current_stereo: &RoomEqChannelLive,
        current_left: &RoomEqChannelLive,
        current_right: &RoomEqChannelLive,
        cx: &App,
    ) {
        if let Some(panel) = &self.stereo.room_eq {
            panel.read(cx).keep_dragged(stereo, current_stereo, cx);
        }
        if let Some(panel) = &self.left.room_eq {
            panel.read(cx).keep_dragged(left, current_left, cx);
        }
        if let Some(panel) = &self.right.room_eq {
            panel.read(cx).keep_dragged(right, current_right, cx);
        }
    }

    pub fn apply_room_eq(
        &mut self,
        stereo: RoomEqChannelLive,
        left: RoomEqChannelLive,
        right: RoomEqChannelLive,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.applying = true;
        self.stereo.room_eq_values = stereo.clone();
        self.left.room_eq_values = left.clone();
        self.right.room_eq_values = right.clone();
        if let Some(panel) = &self.stereo.room_eq {
            panel.update(cx, |panel, cx| panel.apply(stereo, window, cx));
        }
        if let Some(panel) = &self.left.room_eq {
            panel.update(cx, |panel, cx| panel.apply(left, window, cx));
        }
        if let Some(panel) = &self.right.room_eq {
            panel.update(cx, |panel, cx| panel.apply(right, window, cx));
        }
        self.applying = false;
        cx.notify();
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
            settings_stereo: self.stereo.settings_values(cx),
            settings_l: self.left.settings_values(cx),
            settings_r: self.right.settings_values(cx),
            eq_stereo: self.stereo.eq_values(cx),
            eq_l: self.left.eq_values(cx),
            eq_r: self.right.eq_values(cx),
            dynamics_stereo: self.stereo.dynamics_values(cx),
            dynamics_l: self.left.dynamics_values(cx),
            dynamics_r: self.right.dynamics_values(cx),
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
        self.stereo.settings_values = live.settings_stereo.clone();
        self.left.settings_values = live.settings_l.clone();
        self.right.settings_values = live.settings_r.clone();
        self.stereo.eq_values = live.eq_stereo.clone();
        self.left.eq_values = live.eq_l.clone();
        self.right.eq_values = live.eq_r.clone();
        self.stereo.dynamics_values = live.dynamics_stereo.clone();
        self.left.dynamics_values = live.dynamics_l.clone();
        self.right.dynamics_values = live.dynamics_r.clone();
        if let Some(settings) = &self.stereo.settings {
            settings.update(cx, |panel, cx| {
                panel.apply(live.settings_stereo.clone(), window, cx);
            });
        }
        if let Some(settings) = &self.left.settings {
            settings.update(cx, |panel, cx| {
                panel.apply(live.settings_l.clone(), window, cx);
            });
        }
        if let Some(settings) = &self.right.settings {
            settings.update(cx, |panel, cx| {
                panel.apply(live.settings_r.clone(), window, cx);
            });
        }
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
        let ids = match side {
            StripSide::Stereo => self.stereo_ids.clone(),
            StripSide::Left => self.left_ids.clone(),
            StripSide::Right => self.right_ids.clone(),
        };
        let (title, chrome_snapshot) = match side {
            StripSide::Stereo => (
                stereo_pair_name(&self.left_name, &self.right_name),
                (
                    self.stereo.mute,
                    self.stereo.solo,
                    self.stereo.selected,
                    self.stereo.popout,
                    self.stereo.settings.clone(),
                    self.stereo.eq.clone(),
                    self.stereo.dynamics.clone(),
                    self.stereo.room_eq.clone(),
                    self.stereo.pan.clone(),
                ),
            ),
            StripSide::Left => (
                self.left_name.to_string(),
                (
                    self.left.mute,
                    self.left.solo,
                    self.left.selected,
                    self.left.popout,
                    self.left.settings.clone(),
                    self.left.eq.clone(),
                    self.left.dynamics.clone(),
                    self.left.room_eq.clone(),
                    self.left.pan.clone(),
                ),
            ),
            StripSide::Right => (
                self.right_name.to_string(),
                (
                    self.right.mute,
                    self.right.solo,
                    self.right.selected,
                    self.right.popout,
                    self.right.settings.clone(),
                    self.right.eq.clone(),
                    self.right.dynamics.clone(),
                    self.right.room_eq.clone(),
                    self.right.pan.clone(),
                ),
            ),
        };
        let (mute, solo, selected, popout, settings, eq, dynamics, room_eq, pan) = chrome_snapshot;
        let chrome = match side {
            StripSide::Stereo => &self.stereo,
            StripSide::Left => &self.left,
            StripSide::Right => &self.right,
        };
        let eq_on = chrome.eq_values(cx).eq;
        let dynamics_on = chrome.dynamics_values(cx).dynamics;
        let room_eq_on = chrome.room_eq_values(cx).enabled;
        let success = theme.success;

        let popout_buttons = div()
            .flex()
            .flex_col()
            .gap(scaled(GAP_1, scale))
            .child(
                Button::new(ids.settings.clone())
                    .small()
                    .compact()
                    .h(scaled(BUTTON_SM, scale))
                    .text_size(scaled(TEXT_SM, scale))
                    .w(scaled_px(POPOUT_BUTTON_WIDTH, scale))
                    .px(scaled(4.0, scale))
                    .label("⚙")
                    .tooltip("Settings")
                    .disabled(!self.interactive)
                    .selected(popout == Some(PopoutKind::Settings))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.toggle_popout(side, PopoutKind::Settings, window, cx);
                    })),
            )
            .when(category.has_eq_dyn(), |this| {
                this.child(enable_mark(
                    eq_on,
                    success,
                    scale,
                    Button::new(ids.eq.clone())
                        .small()
                        .compact()
                        .h(scaled(BUTTON_SM, scale))
                        .text_size(scaled(TEXT_SM, scale))
                        .w(scaled_px(POPOUT_BUTTON_WIDTH, scale))
                        .px(scaled(4.0, scale))
                        .label("EQ")
                        .tooltip("Equalizer")
                        .disabled(!self.interactive)
                        .selected(popout == Some(PopoutKind::Eq))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.toggle_popout(side, PopoutKind::Eq, window, cx);
                        })),
                ))
                .child(enable_mark(
                    dynamics_on,
                    success,
                    scale,
                    Button::new(ids.dynamics.clone())
                        .small()
                        .compact()
                        .h(scaled(BUTTON_SM, scale))
                        .text_size(scaled(TEXT_SM, scale))
                        .w(scaled_px(POPOUT_BUTTON_WIDTH, scale))
                        .px(scaled(4.0, scale))
                        .label("D")
                        .tooltip("Dynamics")
                        .disabled(!self.interactive)
                        .selected(popout == Some(PopoutKind::Dynamics))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.toggle_popout(side, PopoutKind::Dynamics, window, cx);
                        })),
                ))
            })
            .when(category.has_room_eq(), |this| {
                this.child(enable_mark(
                    room_eq_on,
                    success,
                    scale,
                    Button::new(ids.room_eq.clone())
                        .small()
                        .compact()
                        .h(scaled(BUTTON_SM, scale))
                        .text_size(scaled(TEXT_SM, scale))
                        .w(scaled_px(POPOUT_BUTTON_WIDTH, scale))
                        .px(scaled(4.0, scale))
                        .label("R")
                        .tooltip("Room Equalizer")
                        .disabled(!self.interactive)
                        .selected(popout == Some(PopoutKind::RoomEq))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.toggle_popout(side, PopoutKind::RoomEq, window, cx);
                        })),
                ))
            });

        let (stereo_checked, meters, fader) = match side {
            StripSide::Stereo => (
                true,
                div()
                    .w(scaled_px(METER_PAIR_WIDTH, scale))
                    .child(
                        MeterPair::new(ids.meters.clone(), peak_l, peak_r)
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
                        LevelMeter::new(ids.meter.clone(), peak_l)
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
                        LevelMeter::new(ids.meter.clone(), peak_r)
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
                Checkbox::new(ids.stereo.clone())
                    .small()
                    .gap(scaled(GAP_2, scale))
                    .text_size(scaled(TEXT_SM, scale))
                    .label("Stereo")
                    .checked(stereo_checked)
                    .disabled(!self.interactive)
                    .on_change(cx.listener(move |this, checked: &bool, window, cx| {
                        if this.interactive && *checked != stereo_checked {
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
            .id(ids.card.clone())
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
            .when(self.interactive, |this| {
                this.on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| {
                        this.chrome_mut(side).selected = true;
                        cx.emit(ChannelStripEvent::Selected);
                        cx.notify();
                    }),
                )
            })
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
                        Button::new(ids.mute.clone())
                            .small()
                            .h(scaled(BUTTON_SM, scale))
                            .text_size(scaled(TEXT_SM, scale))
                            .label("M")
                            .tooltip("Mute")
                            .disabled(!self.interactive)
                            .selected(mute)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if !this.interactive {
                                    return;
                                }
                                let chrome = this.chrome_mut(side);
                                chrome.mute = !chrome.mute;
                                cx.emit(ChannelStripEvent::Mute(chrome.mute));
                                cx.emit(ChannelStripEvent::Edited);
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new(ids.solo.clone())
                            .small()
                            .h(scaled(BUTTON_SM, scale))
                            .text_size(scaled(TEXT_SM, scale))
                            .label("S")
                            .tooltip("Solo")
                            .disabled(!self.interactive)
                            .selected(solo)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if !this.interactive {
                                    return;
                                }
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
                    .id(ids.box_wheel.clone())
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
                            .disabled(!self.interactive)
                            .h(scaled(INPUT_SM, scale))
                            .text_size(scaled(TEXT_SM, scale)),
                    ),
            );

        let panel = popout.map(|kind| {
            let mut body = div()
                .id(ids.popout.clone())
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
                .when(kind == PopoutKind::RoomEq, |this| this.overflow_hidden())
                .when(kind != PopoutKind::RoomEq, |this| this.overflow_y_scroll())
                .when(
                    kind != PopoutKind::Eq
                        && kind != PopoutKind::Dynamics
                        && kind != PopoutKind::RoomEq,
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
                if let Some(settings) = settings {
                    body = body.child(settings);
                }
            } else if kind == PopoutKind::Eq {
                if let Some(eq) = eq {
                    body = body.child(eq);
                }
            } else if kind == PopoutKind::RoomEq {
                if let Some(room_eq) = room_eq {
                    body = body.child(room_eq);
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

    fn toggle_popout(
        &mut self,
        side: StripSide,
        kind: PopoutKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let opening = self.chrome_mut(side).popout != Some(kind);
        if opening {
            self.ensure_popout(side, kind, window, cx);
            self.refresh_open_popout(side, kind, window, cx);
        }
        let chrome = self.chrome_mut(side);
        chrome.popout = if opening { Some(kind) } else { None };
        cx.emit(ChannelStripEvent::Popout(chrome.popout));
        cx.emit(ChannelStripEvent::Edited);
        cx.notify();
    }

    fn ensure_popout(
        &mut self,
        side: StripSide,
        kind: PopoutKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let category = self.category;
        let pair = self.pair.clone();
        let scale = self.ui_scale;
        let chrome = self.chrome_mut(side);
        match kind {
            PopoutKind::Settings if chrome.settings.is_none() => {
                let values = chrome.settings_values.clone();
                let submix_stereo = chrome.submix_stereo;
                let settings = cx.new(|cx| {
                    SettingsPanel::new(
                        format!("{}-settings", chrome.id),
                        category,
                        pair,
                        window,
                        cx,
                    )
                });
                settings.update(cx, |panel, cx| {
                    panel.set_ui_scale(scale, cx);
                    panel.set_submix_stereo(submix_stereo, cx);
                    panel.apply(values, window, cx);
                });
                self._subscriptions
                    .push(cx.observe(&settings, |this, _, cx| {
                        if !this.applying_scale {
                            this.emit_edited(cx);
                        }
                    }));
                self.chrome_mut(side).settings = Some(settings);
            }
            PopoutKind::Eq if category.has_eq_dyn() && chrome.eq.is_none() => {
                let values = chrome.eq_values.clone();
                let eq =
                    cx.new(|cx| EqPanel::new(format!("{}-eq", chrome.id), category, window, cx));
                eq.update(cx, |panel, cx| {
                    panel.set_ui_scale(scale, cx);
                    panel.apply(values, window, cx);
                });
                self._subscriptions.push(cx.observe(&eq, |this, _, cx| {
                    if !this.applying_scale {
                        this.emit_edited(cx);
                    }
                }));
                self.chrome_mut(side).eq = Some(eq);
            }
            PopoutKind::Dynamics if category.has_eq_dyn() && chrome.dynamics.is_none() => {
                let values = chrome.dynamics_values.clone();
                let dynamics =
                    cx.new(|cx| DynamicsPanel::new(format!("{}-dyn", chrome.id), window, cx));
                dynamics.update(cx, |panel, cx| {
                    panel.set_ui_scale(scale, cx);
                    panel.apply(values, window, cx);
                });
                self._subscriptions
                    .push(cx.observe(&dynamics, |this, _, cx| {
                        if !this.applying_scale {
                            this.emit_edited(cx);
                        }
                    }));
                self.chrome_mut(side).dynamics = Some(dynamics);
            }
            PopoutKind::RoomEq if category.has_room_eq() && chrome.room_eq.is_none() => {
                let values = chrome.room_eq_values.clone();
                let room_eq =
                    cx.new(|cx| RoomEqPanel::new(format!("{}-roomeq", chrome.id), window, cx));
                room_eq.update(cx, |panel, cx| {
                    panel.set_ui_scale(scale, cx);
                    panel.apply(values, window, cx);
                });
                self._subscriptions
                    .push(cx.observe(&room_eq, |this, _, cx| {
                        if !this.applying_scale {
                            this.emit_edited(cx);
                        }
                    }));
                self.chrome_mut(side).room_eq = Some(room_eq);
            }
            _ => {}
        }
    }

    fn refresh_open_popout(
        &mut self,
        side: StripSide,
        kind: PopoutKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let scale = self.ui_scale;
        let chrome = self.chrome_mut(side);
        match kind {
            PopoutKind::Settings => {
                if let Some(settings) = chrome.settings.clone() {
                    let values = chrome.settings_values.clone();
                    let submix_stereo = chrome.submix_stereo;
                    settings.update(cx, |panel, cx| {
                        panel.set_ui_scale(scale, cx);
                        panel.set_submix_stereo(submix_stereo, cx);
                        panel.apply(values, window, cx);
                    });
                }
            }
            PopoutKind::Eq => {
                if let Some(eq) = chrome.eq.clone() {
                    let values = chrome.eq_values.clone();
                    eq.update(cx, |panel, cx| {
                        panel.set_ui_scale(scale, cx);
                        panel.apply(values, window, cx);
                    });
                }
            }
            PopoutKind::Dynamics => {
                if let Some(dynamics) = chrome.dynamics.clone() {
                    let values = chrome.dynamics_values.clone();
                    dynamics.update(cx, |panel, cx| {
                        panel.set_ui_scale(scale, cx);
                        panel.apply(values, window, cx);
                    });
                }
            }
            PopoutKind::RoomEq => {
                if let Some(room_eq) = chrome.room_eq.clone() {
                    let values = chrome.room_eq_values.clone();
                    room_eq.update(cx, |panel, cx| {
                        panel.set_ui_scale(scale, cx);
                        panel.apply(values, window, cx);
                    });
                }
            }
        }
    }
}

fn enable_mark(active: bool, success: Hsla, scale: f32, button: Button) -> impl IntoElement {
    div()
        .relative()
        .w(scaled_px(POPOUT_BUTTON_WIDTH, scale))
        .h(scaled(BUTTON_SM, scale))
        .child(button)
        .when(active, |this| {
            this.child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .h(scaled(2.0, scale))
                    .bg(success),
            )
        })
}

fn popout_width(kind: PopoutKind) -> f32 {
    match kind {
        PopoutKind::Eq => EQ_POPOUT_WIDTH,
        PopoutKind::Dynamics => DYNAMICS_POPOUT_WIDTH,
        PopoutKind::Settings => SETTINGS_POPOUT_WIDTH,
        PopoutKind::RoomEq => ROOM_EQ_POPOUT_WIDTH,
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
        assert!(StripCategory::OutputAnalog.has_room_eq());
        assert!(StripCategory::OutputPhones.has_room_eq());
        assert!(StripCategory::OutputDigital.has_room_eq());
        assert!(!StripCategory::InputMicLine.has_room_eq());
        assert!(!StripCategory::Playback.has_room_eq());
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

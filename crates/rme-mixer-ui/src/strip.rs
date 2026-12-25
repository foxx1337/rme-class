//! Channel-strip shell for one UCX II category.

use gpui_kit::base::ElementExt;
use gpui_kit::base::Selectable;
use gpui_kit::component::button::Button;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::ActiveTheme;
use gpui_kit::component::Sizable as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::db::VolumeScale;
use crate::meter::LevelMeter;
use crate::pair::{stereo_pair_name, VolumePair};
use crate::settings::SettingsPanel;
use crate::stereo::StereoVolume;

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
}

/// Per-strip chrome: mute, solo, selection, and pop-out panels.
struct StripChrome {
    settings: Entity<SettingsPanel>,
    mute: bool,
    solo: bool,
    selected: bool,
    popout: Option<PopoutKind>,
    height: Option<Pixels>,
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
        Self {
            settings,
            mute: false,
            solo: false,
            selected: false,
            popout: None,
            height: None,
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
    _pair_observe: Subscription,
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
        let pair_observe = cx.observe(&pair, |_, _, cx| cx.notify());
        Self {
            id,
            category,
            left_name,
            right_name,
            pair,
            stereo: stereo_chrome,
            left,
            right,
            _pair_observe: pair_observe,
        }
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
        let category = self.category;
        let pair = self.pair.read(cx);
        let stereo_on = pair.volume().stereo;
        let (peak_l, peak_r) = pair.peaks();
        let left_fader = pair.left_fader();
        let right_fader = pair.right_fader();
        let (card_id, title, chrome_snapshot) = match side {
            StripSide::Stereo => (
                format!("{}-stereo", self.id),
                stereo_pair_name(&self.left_name, &self.right_name),
                (
                    self.stereo.mute,
                    self.stereo.solo,
                    self.stereo.selected,
                    self.stereo.popout,
                    self.stereo.height,
                    self.stereo.settings.clone(),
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
                    self.left.height,
                    self.left.settings.clone(),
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
                    self.right.height,
                    self.right.settings.clone(),
                ),
            ),
        };
        let (mute, solo, selected, popout, strip_height, settings) = chrome_snapshot;
        let entity = cx.entity().clone();

        let faders = match side {
            StripSide::Stereo => self.pair.clone().into_any_element(),
            StripSide::Left => div()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    Switch::new(SharedString::from(format!("{card_id}-stereo")))
                        .small()
                        .label("Stereo")
                        .checked(false)
                        .on_change(cx.listener(|this, checked, window, cx| {
                            if *checked {
                                this.pair
                                    .update(cx, |pair, cx| pair.set_stereo(true, window, cx));
                            }
                        })),
                )
                .child(
                    div()
                        .flex()
                        .items_end()
                        .gap_1()
                        .child(LevelMeter::new(format!("{card_id}-meter"), peak_l).height(px(220.)))
                        .child(left_fader),
                )
                .into_any_element(),
            StripSide::Right => div()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    Switch::new(SharedString::from(format!("{card_id}-stereo")))
                        .small()
                        .label("Stereo")
                        .checked(false)
                        .on_change(cx.listener(|this, checked, window, cx| {
                            if *checked {
                                this.pair
                                    .update(cx, |pair, cx| pair.set_stereo(true, window, cx));
                            }
                        })),
                )
                .child(
                    div()
                        .flex()
                        .items_end()
                        .gap_1()
                        .child(LevelMeter::new(format!("{card_id}-meter"), peak_r).height(px(220.)))
                        .child(right_fader),
                )
                .into_any_element(),
        };
        let _ = stereo_on;

        let strip = div()
            .id(SharedString::from(format!("{card_id}-card")))
            .on_prepaint(move |bounds, _, cx| {
                entity.update(cx, |this, cx| {
                    let chrome = this.chrome_mut(side);
                    if chrome.height != Some(bounds.size.height) {
                        chrome.height = Some(bounds.size.height);
                        cx.notify();
                    }
                });
            })
            .flex()
            .flex_col()
            .gap_1()
            .p_2()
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
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(category.label()),
            )
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.foreground)
                    .child(title),
            )
            .child(
                div()
                    .flex()
                    .gap_1()
                    .child(
                        Button::new(SharedString::from(format!("{card_id}-mute")))
                            .small()
                            .label("M")
                            .selected(mute)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let chrome = this.chrome_mut(side);
                                chrome.mute = !chrome.mute;
                                cx.emit(ChannelStripEvent::Mute(chrome.mute));
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new(SharedString::from(format!("{card_id}-solo")))
                            .small()
                            .label("S")
                            .selected(solo)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let chrome = this.chrome_mut(side);
                                chrome.solo = !chrome.solo;
                                cx.emit(ChannelStripEvent::Solo(chrome.solo));
                                cx.notify();
                            })),
                    ),
            )
            .child(faders)
            .when(category.has_submix(), |this| {
                this.child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child("Analog 1/2"),
                )
            })
            .child(
                div()
                    .flex()
                    .gap_1()
                    .child(
                        Button::new(SharedString::from(format!("{card_id}-settings")))
                            .small()
                            .label("Settings")
                            .selected(popout == Some(PopoutKind::Settings))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.toggle_popout(side, PopoutKind::Settings, cx);
                            })),
                    )
                    .when(category.has_eq_dyn(), |this| {
                        this.child(
                            Button::new(SharedString::from(format!("{card_id}-eq")))
                                .small()
                                .label("EQ")
                                .selected(popout == Some(PopoutKind::Eq))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.toggle_popout(side, PopoutKind::Eq, cx);
                                })),
                        )
                        .child(
                            Button::new(SharedString::from(format!("{card_id}-dyn")))
                                .small()
                                .label("D")
                                .selected(popout == Some(PopoutKind::Dynamics))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.toggle_popout(side, PopoutKind::Dynamics, cx);
                                })),
                        )
                    }),
            );

        let panel = popout.map(|kind| {
            let mut body = div()
                .id(SharedString::from(format!("{card_id}-popout")))
                .flex()
                .flex_col()
                .gap_1()
                .p_2()
                .rounded_md()
                .border_1()
                .border_color(theme.border)
                .bg(theme.background)
                .min_w(px(180.))
                .overflow_y_scroll()
                .when_some(strip_height, |this, height| this.h(height))
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(kind.title()),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(category.label()),
                );
            if kind == PopoutKind::Settings {
                body = body.child(settings);
            } else {
                let lines: &[&str] = match kind {
                    PopoutKind::Eq => &["EQ enable", "Plot", "Band 1/2/3", "Low Cut"],
                    PopoutKind::Dynamics => &["Dynamics", "Compressor", "Expander", "Auto Level"],
                    PopoutKind::Settings => &[],
                };
                for line in lines {
                    body = body.child(div().text_xs().text_color(theme.foreground).child(*line));
                }
                body = body.child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child("Stub for this review. Fields come later."),
                );
            }
            body
        });

        div()
            .flex()
            .items_start()
            .gap_2()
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
        cx.notify();
    }
}

impl Render for ChannelStrip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.pair.read(cx).volume().stereo {
            self.render_strip(StripSide::Stereo, cx).into_any_element()
        } else {
            div()
                .flex()
                .items_start()
                .gap_2()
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
    }
}

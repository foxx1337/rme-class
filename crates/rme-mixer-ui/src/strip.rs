//! Channel-strip shell for one UCX II category.

use gpui_kit::component::button::Button;
use gpui_kit::component::ActiveTheme;
use gpui_kit::component::Sizable as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::base::Selectable;
use gpui_kit::*;

use crate::db::VolumeScale;
use crate::pair::{stereo_pair_name, VolumePair};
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

    pub fn settings_stub(self) -> &'static [&'static str] {
        match self {
            Self::InputMicLine => &[
                "Stereo",
                "48V",
                "Gain",
                "Autoset",
                "FX Send",
                "Width",
                "M/S Proc.",
                "Phase L/R",
                "Low Cut",
            ],
            Self::InputInstLine => &[
                "Stereo",
                "Instr. / hi-Z",
                "Reflevel +13/+19",
                "Gain",
                "Autoset",
                "FX Send",
                "Width",
                "M/S Proc.",
                "Phase L/R",
                "Low Cut",
            ],
            Self::InputAnalog => &[
                "Stereo",
                "Reflevel +13/+19",
                "Gain",
                "Autoset",
                "FX Send",
                "Width",
                "M/S Proc.",
                "Phase L/R",
                "Low Cut",
            ],
            Self::InputDigital => &[
                "Stereo",
                "FX Send",
                "Width",
                "M/S Proc.",
                "Phase L/R",
                "Low Cut",
            ],
            Self::Playback => &["Stereo", "Width", "FX Send", "Phase L/R", "M/S Proc."],
            Self::OutputAnalog => &[
                "Stereo",
                "Reflevel +4/+13/+19",
                "FX Return",
                "Width",
                "Phase L/R",
                "Low Cut",
                "Crossfeed",
                "Volume cal",
            ],
            Self::OutputPhones => &[
                "Stereo",
                "Reflevel Low/High",
                "FX Return",
                "Width",
                "Phase L/R",
                "Low Cut",
                "Crossfeed",
                "Volume cal",
            ],
            Self::OutputDigital => &["Stereo", "FX Return", "Width", "Phase L/R", "Low Cut"],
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
}

/// One category strip: mute, solo, `VolumePair`, and pop-out buttons.
pub struct ChannelStrip {
    id: SharedString,
    category: StripCategory,
    left_name: SharedString,
    right_name: SharedString,
    pair: Entity<VolumePair>,
    mute: bool,
    solo: bool,
    selected: bool,
    popout: Option<PopoutKind>,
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
        Self {
            id,
            category,
            left_name,
            right_name,
            pair,
            mute: false,
            solo: false,
            selected: false,
            popout: None,
        }
    }

    pub fn set_peaks(&mut self, left_db: f32, right_db: f32, cx: &mut Context<Self>) {
        self.pair
            .update(cx, |pair, cx| pair.set_peaks(left_db, right_db, cx));
    }

    pub fn set_selected(&mut self, selected: bool, cx: &mut Context<Self>) {
        if self.selected != selected {
            self.selected = selected;
            cx.notify();
        }
    }

    fn toggle_popout(&mut self, kind: PopoutKind, cx: &mut Context<Self>) {
        self.popout = if self.popout == Some(kind) {
            None
        } else {
            Some(kind)
        };
        cx.emit(ChannelStripEvent::Popout(self.popout));
        cx.notify();
    }

    fn title(&self, cx: &App) -> SharedString {
        let stereo = self.pair.read(cx).volume().stereo;
        if stereo {
            stereo_pair_name(&self.left_name, &self.right_name).into()
        } else {
            format!("{}  {}", self.left_name, self.right_name).into()
        }
    }
}

impl Render for ChannelStrip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let title = self.title(cx);
        let popout = self.popout;
        let mute = self.mute;
        let solo = self.solo;
        let selected = self.selected;
        let category = self.category;
        let id = self.id.clone();

        let strip = div()
            .id(SharedString::from(format!("{id}-card")))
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
                cx.listener(|this, _, _, cx| {
                    this.selected = true;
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
                        Button::new(SharedString::from(format!("{id}-mute")))
                            .small()
                            .label("M")
                            .selected(mute)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.mute = !this.mute;
                                cx.emit(ChannelStripEvent::Mute(this.mute));
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new(SharedString::from(format!("{id}-solo")))
                            .small()
                            .label("S")
                            .selected(solo)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.solo = !this.solo;
                                cx.emit(ChannelStripEvent::Solo(this.solo));
                                cx.notify();
                            })),
                    ),
            )
            .child(self.pair.clone())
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
                        Button::new(SharedString::from(format!("{id}-settings")))
                            .small()
                            .label("Settings")
                            .selected(popout == Some(PopoutKind::Settings))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.toggle_popout(PopoutKind::Settings, cx);
                            })),
                    )
                    .when(category.has_eq_dyn(), |this| {
                        this.child(
                            Button::new(SharedString::from(format!("{id}-eq")))
                                .small()
                                .label("EQ")
                                .selected(popout == Some(PopoutKind::Eq))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.toggle_popout(PopoutKind::Eq, cx);
                                })),
                        )
                        .child(
                            Button::new(SharedString::from(format!("{id}-dyn")))
                                .small()
                                .label("D")
                                .selected(popout == Some(PopoutKind::Dynamics))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.toggle_popout(PopoutKind::Dynamics, cx);
                                })),
                        )
                    }),
            );

        let panel = popout.map(|kind| {
            let mut body = div()
                .flex()
                .flex_col()
                .gap_1()
                .p_2()
                .rounded_md()
                .border_1()
                .border_color(theme.border)
                .bg(theme.background)
                .min_w(px(160.))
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
            let lines: &[&str] = match kind {
                PopoutKind::Settings => category.settings_stub(),
                PopoutKind::Eq => &["EQ enable", "Plot", "Band 1/2/3", "Low Cut"],
                PopoutKind::Dynamics => &["Dynamics", "Compressor", "Expander", "Auto Level"],
            };
            for line in lines {
                body = body.child(div().text_xs().text_color(theme.foreground).child(*line));
            }
            body.child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child("Stub for this review. Fields come later."),
            )
        });

        div()
            .flex()
            .items_start()
            .gap_2()
            .child(strip)
            .when_some(panel, |this, panel| this.child(panel))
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
}

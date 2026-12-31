//! Stereo-linked volume pair that splits into two separate mono strips.

use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::ActiveTheme;
use gpui_kit::component::Sizable as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::balance::{BalanceControl, BalanceEvent};
use crate::db::VolumeScale;
use crate::fader::{VolumeFader, VolumeFaderEvent};
use crate::meter::{LevelMeter, MeterPair};
use crate::scale::{scaled, GAP_1, GAP_2, TEXT_SM};
use crate::stereo::{ChannelSide, StereoVolume};

/// Main strip fader travel, sized so the fixed strip matches Settings.
pub(crate) const FADER_HEIGHT: Pixels = px(160.);

/// Events from a [`VolumePair`].
#[derive(Clone, Copy, Debug)]
pub enum VolumePairEvent {
    Changed(StereoVolume),
    Balance(i16),
}

/// Combine two channel names into a stereo pair label.
///
/// `"Analog 5"` and `"Analog 6"` become `"Analog 5/6"`. Names that share a
/// trailing ` L` / ` R` become `"SPDIF"`. Otherwise the two names are joined
/// with `/`.
pub fn stereo_pair_name(left: &str, right: &str) -> String {
    if let (Some((left_prefix, left_num)), Some((right_prefix, right_num))) =
        (split_trailing_number(left), split_trailing_number(right))
    {
        if left_prefix == right_prefix {
            return format!("{left_prefix}{left_num}/{right_num}");
        }
    }
    if let (Some(left_prefix), Some(right_prefix)) =
        (left.strip_suffix(" L"), right.strip_suffix(" R"))
    {
        if left_prefix == right_prefix && !left_prefix.is_empty() {
            return left_prefix.to_string();
        }
    }
    format!("{left}/{right}")
}

fn split_trailing_number(name: &str) -> Option<(&str, &str)> {
    let digit_at = name
        .char_indices()
        .rev()
        .take_while(|(_, ch)| ch.is_ascii_digit())
        .last()
        .map(|(i, _)| i)?;
    if digit_at == 0 {
        return None;
    }
    Some((&name[..digit_at], &name[digit_at..]))
}

/// Reusable volume control: stereo shows meters, balance, and one linked fader.
/// Mono splits into two separate strip cards with no pan.
///
/// Strip titles come from the two channel names. Stereo shows
/// [`stereo_pair_name`]; split shows each channel name.
pub struct VolumePair {
    id: SharedString,
    left_name: SharedString,
    right_name: SharedString,
    volume: StereoVolume,
    peak_l: f32,
    peak_r: f32,
    linked: Entity<VolumeFader>,
    left: Entity<VolumeFader>,
    right: Entity<VolumeFader>,
    balance: Entity<BalanceControl>,
    chrome: bool,
    disabled: bool,
    ui_scale: f32,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<VolumePairEvent> for VolumePair {}

impl VolumePair {
    pub fn new(
        id: impl Into<SharedString>,
        left_name: impl Into<SharedString>,
        right_name: impl Into<SharedString>,
        volume: StereoVolume,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let id = id.into();
        let left_name = left_name.into();
        let right_name = right_name.into();
        let scale = volume.scale;
        let linked = cx.new(|cx| {
            VolumeFader::new(format!("{id}-linked"), "", volume.left_db(), window, cx)
                .scale(scale)
                .height(FADER_HEIGHT)
                .hide_box()
        });
        let left = cx.new(|cx| {
            VolumeFader::new(format!("{id}-left"), "", volume.left_db(), window, cx)
                .scale(scale)
                .height(FADER_HEIGHT)
                .hide_box()
        });
        let right = cx.new(|cx| {
            VolumeFader::new(format!("{id}-right"), "", volume.right_db(), window, cx)
                .scale(scale)
                .height(FADER_HEIGHT)
                .hide_box()
        });
        let balance = cx.new(|cx| BalanceControl::new(format!("{id}-balance"), 0, cx));

        let subscriptions = vec![
            cx.subscribe_in(
                &linked,
                window,
                |this, _, event: &VolumeFaderEvent, window, cx| {
                    this.on_fader(ChannelSide::Left, event, true, window, cx);
                },
            ),
            cx.subscribe_in(
                &left,
                window,
                |this, _, event: &VolumeFaderEvent, window, cx| {
                    this.on_fader(ChannelSide::Left, event, false, window, cx);
                },
            ),
            cx.subscribe_in(
                &right,
                window,
                |this, _, event: &VolumeFaderEvent, window, cx| {
                    this.on_fader(ChannelSide::Right, event, false, window, cx);
                },
            ),
            cx.subscribe(&balance, |_, _, event: &BalanceEvent, cx| {
                let BalanceEvent::Change(value) = event;
                cx.emit(VolumePairEvent::Balance(*value));
                cx.notify();
            }),
        ];

        Self {
            id,
            left_name,
            right_name,
            volume,
            peak_l: f32::NEG_INFINITY,
            peak_r: f32::NEG_INFINITY,
            linked,
            left,
            right,
            balance,
            chrome: true,
            disabled: false,
            ui_scale: 1.0,
            _subscriptions: subscriptions,
        }
    }

    /// Hide the pair card and title when a channel-strip shell draws them.
    pub fn chrome(mut self, chrome: bool) -> Self {
        self.chrome = chrome;
        self
    }

    pub fn volume(&self) -> StereoVolume {
        self.volume
    }

    pub fn left_fader(&self) -> Entity<VolumeFader> {
        self.left.clone()
    }

    pub fn right_fader(&self) -> Entity<VolumeFader> {
        self.right.clone()
    }

    pub fn linked_fader(&self) -> Entity<VolumeFader> {
        self.linked.clone()
    }

    pub fn balance(&self) -> Entity<crate::balance::BalanceControl> {
        self.balance.clone()
    }

    pub fn peaks(&self) -> (f32, f32) {
        (self.peak_l, self.peak_r)
    }

    pub fn set_peaks(&mut self, left_db: f32, right_db: f32, cx: &mut Context<Self>) {
        if self.peak_l == left_db && self.peak_r == right_db {
            return;
        }
        self.peak_l = left_db;
        self.peak_r = right_db;
        cx.notify();
    }

    pub fn set_disabled(&mut self, disabled: bool, cx: &mut Context<Self>) {
        if self.disabled == disabled {
            return;
        }
        self.disabled = disabled;
        self.linked
            .update(cx, |fader, cx| fader.set_disabled(disabled, cx));
        self.left
            .update(cx, |fader, cx| fader.set_disabled(disabled, cx));
        self.right
            .update(cx, |fader, cx| fader.set_disabled(disabled, cx));
        self.balance
            .update(cx, |balance, cx| balance.set_disabled(disabled, cx));
        cx.notify();
    }

    pub fn set_ui_scale(&mut self, scale: f32, cx: &mut Context<Self>) {
        if (self.ui_scale - scale).abs() <= f32::EPSILON {
            return;
        }
        self.ui_scale = scale;
        self.linked
            .update(cx, |fader, cx| fader.set_ui_scale(scale, cx));
        self.left
            .update(cx, |fader, cx| fader.set_ui_scale(scale, cx));
        self.right
            .update(cx, |fader, cx| fader.set_ui_scale(scale, cx));
        self.balance
            .update(cx, |balance, cx| balance.set_ui_scale(scale, cx));
    }

    pub fn volume_dragging(&self, cx: &App) -> bool {
        self.linked.read(cx).is_dragging()
            || self.left.read(cx).is_dragging()
            || self.right.read(cx).is_dragging()
    }

    /// Apply hardware or mix levels without emitting a user edit.
    pub fn apply_levels(
        &mut self,
        stereo: bool,
        left_db: f32,
        right_db: f32,
        balance: i16,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if stereo {
            self.volume = StereoVolume::new(self.volume.scale, true, left_db, right_db);
        } else {
            self.volume.set_stereo(false);
            self.volume.set_left(left_db);
            self.volume.set_right(right_db);
        }
        self.balance
            .update(cx, |control, cx| control.set_value(balance, cx));
        self.sync_faders(window, cx);
        cx.notify();
    }

    pub fn set_stereo(&mut self, stereo: bool, window: &mut Window, cx: &mut Context<Self>) {
        if stereo {
            if !self.volume.stereo {
                let (_, balance) = crate::stereo::join_from_mono(
                    self.volume.scale,
                    self.volume.left_db(),
                    self.volume.right_db(),
                );
                self.volume.link_from_louder();
                self.balance
                    .update(cx, |control, cx| control.set_value(balance, cx));
            }
        } else if self.volume.stereo {
            let balance = self.balance.read(cx).value();
            let (left, right) = crate::stereo::apply_balance_split(
                self.volume.scale,
                self.volume.left_db(),
                balance,
            );
            self.volume.set_stereo(false);
            self.volume.set_left(left);
            self.volume.set_right(right);
        }
        self.sync_faders(window, cx);
        cx.emit(VolumePairEvent::Changed(self.volume));
        cx.notify();
    }

    fn on_fader(
        &mut self,
        side: ChannelSide,
        event: &VolumeFaderEvent,
        linked: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let db = match event {
            VolumeFaderEvent::Change(db) | VolumeFaderEvent::Release(db) => *db,
        };
        if linked {
            self.volume.set_left(db);
        } else {
            self.volume.set_side(side, db);
        }
        self.sync_faders(window, cx);
        cx.emit(VolumePairEvent::Changed(self.volume));
        cx.notify();
    }

    fn sync_faders(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let left = self.volume.left_db();
        let right = self.volume.right_db();
        self.linked
            .update(cx, |fader, cx| fader.set_value_db(left, window, cx));
        self.left
            .update(cx, |fader, cx| fader.set_value_db(left, window, cx));
        self.right
            .update(cx, |fader, cx| fader.set_value_db(right, window, cx));
    }

    fn strip_card(
        theme: &gpui_kit::component::Theme,
        scale: f32,
        child: impl IntoElement,
    ) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap(scaled(GAP_1, scale))
            .p(scaled(GAP_2, scale))
            .rounded_md()
            .border_1()
            .border_color(theme.border)
            .bg(theme.background)
            .child(child)
    }

    fn strip_title(
        theme: &gpui_kit::component::Theme,
        title: SharedString,
        scale: f32,
    ) -> impl IntoElement {
        div()
            .text_size(scaled(TEXT_SM, scale))
            .whitespace_nowrap()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(theme.foreground)
            .child(title)
    }

    fn stereo_checkbox(&self, stereo: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let checkbox_id = SharedString::from(format!("{}-stereo", self.id));
        Checkbox::new(checkbox_id)
            .small()
            .gap(scaled(GAP_2, self.ui_scale))
            .text_size(scaled(TEXT_SM, self.ui_scale))
            .label("Stereo")
            .checked(stereo)
            .on_change(cx.listener(|this, checked, window, cx| {
                this.set_stereo(*checked, window, cx);
            }))
    }
}

impl Render for VolumePair {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let stereo = self.volume.stereo;
        let ui_scale = self.ui_scale;

        if stereo {
            let title = SharedString::from(stereo_pair_name(&self.left_name, &self.right_name));
            let body = div()
                .flex()
                .flex_col()
                .gap(scaled(GAP_1, ui_scale))
                .when(self.chrome, |this| {
                    this.child(Self::strip_title(&theme, title, ui_scale))
                })
                .child(self.stereo_checkbox(stereo, cx))
                .child(self.balance.clone())
                .child(
                    div()
                        .flex()
                        .items_end()
                        .gap(scaled(GAP_1, ui_scale))
                        .child(
                            MeterPair::new(format!("{}-meters", self.id), self.peak_l, self.peak_r)
                                .height(FADER_HEIGHT)
                                .ui_scale(ui_scale),
                        )
                        .child(self.linked.clone()),
                );
            if self.chrome {
                Self::strip_card(&theme, ui_scale, body).into_any_element()
            } else {
                body.into_any_element()
            }
        } else {
            let left_card = div()
                .flex()
                .flex_col()
                .gap(scaled(GAP_1, ui_scale))
                .when(self.chrome, |this| {
                    this.child(Self::strip_title(&theme, self.left_name.clone(), ui_scale))
                })
                .child(
                    div()
                        .flex()
                        .items_end()
                        .gap(scaled(GAP_1, ui_scale))
                        .child(
                            LevelMeter::new(format!("{}-meter-l", self.id), self.peak_l)
                                .height(FADER_HEIGHT)
                                .ui_scale(ui_scale),
                        )
                        .child(self.left.clone()),
                );
            let right_card = div()
                .flex()
                .flex_col()
                .gap(scaled(GAP_1, ui_scale))
                .when(self.chrome, |this| {
                    this.child(Self::strip_title(&theme, self.right_name.clone(), ui_scale))
                })
                .child(
                    div()
                        .flex()
                        .items_end()
                        .gap(scaled(GAP_1, ui_scale))
                        .child(
                            LevelMeter::new(format!("{}-meter-r", self.id), self.peak_r)
                                .height(FADER_HEIGHT)
                                .ui_scale(ui_scale),
                        )
                        .child(self.right.clone()),
                );
            div()
                .flex()
                .flex_col()
                .gap(scaled(GAP_1, ui_scale))
                .child(self.stereo_checkbox(stereo, cx))
                .child(
                    div()
                        .flex()
                        .gap(scaled(GAP_2, ui_scale))
                        .child(if self.chrome {
                            Self::strip_card(&theme, ui_scale, left_card).into_any_element()
                        } else {
                            left_card.into_any_element()
                        })
                        .child(if self.chrome {
                            Self::strip_card(&theme, ui_scale, right_card).into_any_element()
                        } else {
                            right_card.into_any_element()
                        }),
                )
                .into_any_element()
        }
    }
}

/// Convenience constructor using mixer defaults.
pub fn mixer_pair(
    id: impl Into<SharedString>,
    left_name: impl Into<SharedString>,
    right_name: impl Into<SharedString>,
    stereo: bool,
    left_db: f32,
    right_db: f32,
    window: &mut Window,
    cx: &mut Context<VolumePair>,
) -> VolumePair {
    VolumePair::new(
        id,
        left_name,
        right_name,
        StereoVolume::new(VolumeScale::mixer(), stereo, left_db, right_db),
        window,
        cx,
    )
}

#[cfg(test)]
mod tests {
    use super::stereo_pair_name;

    #[test]
    fn stereo_name_joins_numbered_channels() {
        assert_eq!(stereo_pair_name("Analog 5", "Analog 6"), "Analog 5/6");
        assert_eq!(stereo_pair_name("Phones 7", "Phones 8"), "Phones 7/8");
        assert_eq!(stereo_pair_name("Mic/Line 1", "Mic/Line 2"), "Mic/Line 1/2");
    }

    #[test]
    fn stereo_name_joins_lr_suffix_and_fallback() {
        assert_eq!(stereo_pair_name("SPDIF L", "SPDIF R"), "SPDIF");
        assert_eq!(stereo_pair_name("AES L", "AES R"), "AES");
        assert_eq!(stereo_pair_name("Main", "Cue"), "Main/Cue");
    }
}

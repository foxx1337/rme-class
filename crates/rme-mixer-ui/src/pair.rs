//! Stereo-linked volume pair that splits into two separate mono strips.

use gpui_kit::component::switch::Switch;
use gpui_kit::component::ActiveTheme;
use gpui_kit::component::Sizable as _;
use gpui_kit::*;

use crate::balance::{BalanceControl, BalanceEvent};
use crate::db::VolumeScale;
use crate::fader::{VolumeFader, VolumeFaderEvent};
use crate::meter::{LevelMeter, MeterPair};
use crate::stereo::{ChannelSide, StereoVolume};

const FADER_HEIGHT: Pixels = px(220.);

/// Events from a [`VolumePair`].
#[derive(Clone, Copy, Debug)]
pub enum VolumePairEvent {
    Changed(StereoVolume),
    Balance(i16),
}

/// Reusable volume control: stereo shows meters, balance, and one linked fader.
/// Mono splits into two separate strip cards with no pan.
pub struct VolumePair {
    id: SharedString,
    title: SharedString,
    volume: StereoVolume,
    peak_l: f32,
    peak_r: f32,
    linked: Entity<VolumeFader>,
    left: Entity<VolumeFader>,
    right: Entity<VolumeFader>,
    balance: Entity<BalanceControl>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<VolumePairEvent> for VolumePair {}

impl VolumePair {
    pub fn new(
        id: impl Into<SharedString>,
        title: impl Into<SharedString>,
        volume: StereoVolume,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let id = id.into();
        let title = title.into();
        let scale = volume.scale;
        let linked = cx.new(|cx| {
            VolumeFader::new(format!("{id}-linked"), "L/R", volume.left_db(), window, cx)
                .scale(scale)
                .height(FADER_HEIGHT)
        });
        let left = cx.new(|cx| {
            VolumeFader::new(format!("{id}-left"), "L", volume.left_db(), window, cx)
                .scale(scale)
                .height(FADER_HEIGHT)
        });
        let right = cx.new(|cx| {
            VolumeFader::new(format!("{id}-right"), "R", volume.right_db(), window, cx)
                .scale(scale)
                .height(FADER_HEIGHT)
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
            title,
            volume,
            peak_l: f32::NEG_INFINITY,
            peak_r: f32::NEG_INFINITY,
            linked,
            left,
            right,
            balance,
            _subscriptions: subscriptions,
        }
    }

    pub fn volume(&self) -> StereoVolume {
        self.volume
    }

    pub fn set_peaks(&mut self, left_db: f32, right_db: f32, cx: &mut Context<Self>) {
        self.peak_l = left_db;
        self.peak_r = right_db;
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

    fn strip_card(theme: &gpui_kit::component::Theme, child: impl IntoElement) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap_1()
            .p_2()
            .rounded_md()
            .border_1()
            .border_color(theme.border)
            .bg(theme.background)
            .child(child)
    }
}

impl Render for VolumePair {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let stereo = self.volume.stereo;
        let switch_id = SharedString::from(format!("{}-stereo", self.id));
        let meter_h = FADER_HEIGHT;

        let header = div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.foreground)
                    .child(self.title.clone()),
            )
            .child(
                Switch::new(switch_id)
                    .small()
                    .label("Stereo")
                    .checked(stereo)
                    .on_change(cx.listener(|this, checked, window, cx| {
                        this.set_stereo(*checked, window, cx);
                    })),
            );

        if stereo {
            Self::strip_card(
                &theme,
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(header)
                    .child(self.balance.clone())
                    .child(
                        div()
                            .flex()
                            .items_end()
                            .gap_1()
                            .child(
                                MeterPair::new(
                                    format!("{}-meters", self.id),
                                    self.peak_l,
                                    self.peak_r,
                                )
                                .height(meter_h),
                            )
                            .child(self.linked.clone()),
                    ),
            )
            .into_any_element()
        } else {
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(header)
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(Self::strip_card(
                            &theme,
                            div()
                                .flex()
                                .items_end()
                                .gap_1()
                                .child(
                                    LevelMeter::new(format!("{}-meter-l", self.id), self.peak_l)
                                        .height(meter_h),
                                )
                                .child(self.left.clone()),
                        ))
                        .child(Self::strip_card(
                            &theme,
                            div()
                                .flex()
                                .items_end()
                                .gap_1()
                                .child(
                                    LevelMeter::new(format!("{}-meter-r", self.id), self.peak_r)
                                        .height(meter_h),
                                )
                                .child(self.right.clone()),
                        )),
                )
                .into_any_element()
        }
    }
}

/// Convenience constructor using mixer defaults.
pub fn mixer_pair(
    id: impl Into<SharedString>,
    title: impl Into<SharedString>,
    stereo: bool,
    left_db: f32,
    right_db: f32,
    window: &mut Window,
    cx: &mut Context<VolumePair>,
) -> VolumePair {
    VolumePair::new(
        id,
        title,
        StereoVolume::new(VolumeScale::mixer(), stereo, left_db, right_db),
        window,
        cx,
    )
}

//! Stereo-linked volume pair that splits into two faders in mono.

use gpui_kit::component::switch::Switch;
use gpui_kit::component::ActiveTheme;
use gpui_kit::*;

use crate::db::VolumeScale;
use crate::fader::{VolumeFader, VolumeFaderEvent};
use crate::stereo::{ChannelSide, StereoVolume};

/// Events from a [`VolumePair`].
#[derive(Clone, Copy, Debug)]
pub enum VolumePairEvent {
    Changed(StereoVolume),
}

/// Reusable volume control: stereo shows one linked fader, mono shows two.
pub struct VolumePair {
    id: SharedString,
    title: SharedString,
    volume: StereoVolume,
    linked: Entity<VolumeFader>,
    left: Entity<VolumeFader>,
    right: Entity<VolumeFader>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<VolumePairEvent> for VolumePair {}

impl VolumePair {
    pub fn new(
        id: impl Into<SharedString>,
        title: impl Into<SharedString>,
        volume: StereoVolume,
        cx: &mut Context<Self>,
    ) -> Self {
        let id = id.into();
        let title = title.into();
        let scale = volume.scale;
        let linked = cx.new(|_| {
            VolumeFader::new(format!("{id}-linked"), "L/R", volume.left_db()).scale(scale)
        });
        let left =
            cx.new(|_| VolumeFader::new(format!("{id}-left"), "L", volume.left_db()).scale(scale));
        let right = cx
            .new(|_| VolumeFader::new(format!("{id}-right"), "R", volume.right_db()).scale(scale));

        let subscriptions = vec![
            cx.subscribe(&linked, |this, _, event: &VolumeFaderEvent, cx| {
                this.on_fader(ChannelSide::Left, event, true, cx);
            }),
            cx.subscribe(&left, |this, _, event: &VolumeFaderEvent, cx| {
                this.on_fader(ChannelSide::Left, event, false, cx);
            }),
            cx.subscribe(&right, |this, _, event: &VolumeFaderEvent, cx| {
                this.on_fader(ChannelSide::Right, event, false, cx);
            }),
        ];

        Self {
            id,
            title,
            volume,
            linked,
            left,
            right,
            _subscriptions: subscriptions,
        }
    }

    pub fn volume(&self) -> StereoVolume {
        self.volume
    }

    pub fn set_stereo(&mut self, stereo: bool, cx: &mut Context<Self>) {
        self.volume.set_stereo(stereo);
        self.sync_faders(cx);
        cx.emit(VolumePairEvent::Changed(self.volume));
        cx.notify();
    }

    fn on_fader(
        &mut self,
        side: ChannelSide,
        event: &VolumeFaderEvent,
        linked: bool,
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
        self.sync_faders(cx);
        cx.emit(VolumePairEvent::Changed(self.volume));
        cx.notify();
    }

    fn sync_faders(&mut self, cx: &mut Context<Self>) {
        let left = self.volume.left_db();
        let right = self.volume.right_db();
        self.linked
            .update(cx, |fader, cx| fader.set_value_db(left, cx));
        self.left
            .update(cx, |fader, cx| fader.set_value_db(left, cx));
        self.right
            .update(cx, |fader, cx| fader.set_value_db(right, cx));
    }
}

impl Render for VolumePair {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let stereo = self.volume.stereo;
        let switch_id = SharedString::from(format!("{}-stereo", self.id));

        div()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .rounded_md()
            .border_1()
            .border_color(theme.border)
            .bg(theme.background)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(self.title.clone()),
                    )
                    .child(
                        Switch::new(switch_id)
                            .label("Stereo")
                            .checked(stereo)
                            .on_change(cx.listener(|this, checked, _, cx| {
                                this.set_stereo(*checked, cx);
                            })),
                    ),
            )
            .child(if stereo {
                div()
                    .flex()
                    .justify_center()
                    .child(self.linked.clone())
                    .into_any_element()
            } else {
                div()
                    .flex()
                    .gap_3()
                    .justify_center()
                    .child(self.left.clone())
                    .child(self.right.clone())
                    .into_any_element()
            })
            .child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(if stereo {
                        format!(
                            "Linked  {}",
                            self.volume.scale.format(self.volume.left_db())
                        )
                    } else {
                        format!(
                            "L {}    R {}",
                            self.volume.scale.format(self.volume.left_db()),
                            self.volume.scale.format(self.volume.right_db())
                        )
                    }),
            )
    }
}

/// Convenience constructor using mixer defaults.
pub fn mixer_pair(
    id: impl Into<SharedString>,
    title: impl Into<SharedString>,
    stereo: bool,
    left_db: f32,
    right_db: f32,
    cx: &mut Context<VolumePair>,
) -> VolumePair {
    VolumePair::new(
        id,
        title,
        StereoVolume::new(VolumeScale::mixer(), stereo, left_db, right_db),
        cx,
    )
}

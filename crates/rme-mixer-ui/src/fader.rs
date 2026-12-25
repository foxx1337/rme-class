//! Vertical volume fader with dB readout.

use gpui_kit::base::ElementExt;
use gpui_kit::component::ActiveTheme;
use gpui_kit::*;

use crate::db::VolumeScale;

const TRACK_WIDTH: f32 = 10.0;
const THUMB_WIDTH: f32 = 32.0;
const THUMB_HEIGHT: f32 = 16.0;
const FADER_WIDTH: f32 = 56.0;
const DEFAULT_HEIGHT: f32 = 220.0;

const TRACK_BG: u32 = 0x3f3f46;
const TRACK_FILL: u32 = 0x2563eb;
const THUMB_BG: u32 = 0xf4f4f5;
const THUMB_BORDER: u32 = 0x18181b;
const ZERO_TICK: u32 = 0xa1a1aa;

/// Events from a [`VolumeFader`].
#[derive(Clone, Copy, Debug)]
pub enum VolumeFaderEvent {
    Change(f32),
    Release(f32),
}

/// Single vertical fader. `-inf` sits at the bottom of the travel.
pub struct VolumeFader {
    id: SharedString,
    label: SharedString,
    scale: VolumeScale,
    value_db: f32,
    height: Pixels,
    dragging: bool,
    track_bounds: Option<Bounds<Pixels>>,
}

impl EventEmitter<VolumeFaderEvent> for VolumeFader {}

impl VolumeFader {
    pub fn new(id: impl Into<SharedString>, label: impl Into<SharedString>, value_db: f32) -> Self {
        let scale = VolumeScale::mixer();
        Self {
            id: id.into(),
            label: label.into(),
            scale,
            value_db: scale.normalize(value_db),
            height: px(DEFAULT_HEIGHT),
            dragging: false,
            track_bounds: None,
        }
    }

    pub fn scale(mut self, scale: VolumeScale) -> Self {
        self.scale = scale;
        self.value_db = scale.normalize(self.value_db);
        self
    }

    pub fn height(mut self, height: Pixels) -> Self {
        self.height = height;
        self
    }

    pub fn value_db(&self) -> f32 {
        self.value_db
    }

    pub fn set_value_db(&mut self, db: f32, cx: &mut Context<Self>) {
        let db = self.scale.normalize(db);
        let same = self.scale.is_neg_inf(db) && self.scale.is_neg_inf(self.value_db)
            || db == self.value_db;
        if !same {
            self.value_db = db;
            cx.notify();
        }
    }

    fn apply_pointer(
        &mut self,
        position: Point<Pixels>,
        emit_release: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(bounds) = self.track_bounds else {
            return;
        };
        let height: f32 = bounds.size.height.into();
        let y: f32 = (position.y - bounds.origin.y).into();
        let db = self.scale.db_from_track_y(y, height);
        let changed = self.scale.thumb_db(db) != self.scale.thumb_db(self.value_db)
            || self.scale.is_neg_inf(db) != self.scale.is_neg_inf(self.value_db);
        self.value_db = db;
        if changed {
            cx.emit(VolumeFaderEvent::Change(self.value_db));
        }
        if emit_release {
            self.dragging = false;
            cx.emit(VolumeFaderEvent::Release(self.value_db));
        }
        cx.notify();
    }

    fn on_mouse_down(&mut self, event: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.dragging = true;
        self.apply_pointer(event.position, false, cx);
    }

    fn on_mouse_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.dragging {
            self.apply_pointer(event.position, false, cx);
        }
    }

    fn on_mouse_up(&mut self, event: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.dragging {
            self.apply_pointer(event.position, true, cx);
        }
    }
}

impl Render for VolumeFader {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let fraction = self.scale.fraction(self.value_db);
        let readout = self.scale.format(self.value_db);
        let zero_frac = self.scale.fraction(0.0);
        let entity = cx.entity().clone();
        let track_h = self.height;
        let fill_h = px((f32::from(track_h) - THUMB_HEIGHT) * fraction + THUMB_HEIGHT / 2.0);
        let thumb_bottom = px((f32::from(track_h) - THUMB_HEIGHT) * fraction);
        let zero_bottom = px((f32::from(track_h) - 1.0) * zero_frac);

        div()
            .id(self.id.clone())
            .flex()
            .flex_col()
            .items_center()
            .gap_1()
            .w(px(FADER_WIDTH))
            .child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(self.label.clone()),
            )
            .child(
                div()
                    .id(SharedString::from(format!("{}-track", self.id)))
                    .relative()
                    .w(px(FADER_WIDTH))
                    .h(track_h)
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
                    .on_mouse_move(cx.listener(Self::on_mouse_move))
                    .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
                    .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
                    .on_prepaint(move |bounds, _, cx| {
                        entity.update(cx, |this, _| {
                            this.track_bounds = Some(bounds);
                        });
                    })
                    .child(
                        div()
                            .absolute()
                            .left(px((FADER_WIDTH - TRACK_WIDTH) / 2.0))
                            .top_0()
                            .w(px(TRACK_WIDTH))
                            .h_full()
                            .rounded_full()
                            .bg(rgb(TRACK_BG)),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(px((FADER_WIDTH - TRACK_WIDTH) / 2.0))
                            .bottom_0()
                            .w(px(TRACK_WIDTH))
                            .h(fill_h)
                            .rounded_full()
                            .bg(rgb(TRACK_FILL)),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(px(4.0))
                            .bottom(zero_bottom)
                            .w(px(FADER_WIDTH - 8.0))
                            .h(px(1.0))
                            .bg(rgb(ZERO_TICK)),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(px((FADER_WIDTH - THUMB_WIDTH) / 2.0))
                            .bottom(thumb_bottom)
                            .w(px(THUMB_WIDTH))
                            .h(px(THUMB_HEIGHT))
                            .rounded_sm()
                            .bg(rgb(THUMB_BG))
                            .border_1()
                            .border_color(rgb(THUMB_BORDER)),
                    ),
            )
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.foreground)
                    .child(readout),
            )
    }
}

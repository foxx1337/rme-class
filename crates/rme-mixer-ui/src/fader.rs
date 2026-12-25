//! Vertical volume fader with a linked numeric box.

use gpui_kit::base::ElementExt;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::ActiveTheme;
use gpui_kit::component::Sizable as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::db::VolumeScale;

const TRACK_WIDTH: f32 = 6.0;
const THUMB_WIDTH: f32 = 20.0;
const THUMB_HEIGHT: f32 = 12.0;
const TRACK_HIT_WIDTH: f32 = 28.0;
const INPUT_WIDTH: f32 = 52.0;
const DEFAULT_HEIGHT: f32 = 220.0;

const PAGE_STEPS: f32 = 10.0;
const FOCUS_RING_WIDTH: f32 = 22.0;
const FOCUS_RING_OPACITY: f32 = 0.5;
const UNITY_DB: f32 = 0.0;
const FADER_MARKS_DB: [f32; 4] = [0.0, -6.0, -12.0, -40.0];
/// Plain-wheel snap window around each mark. Three 0.1 dB ticks.
const WHEEL_SNAP_DB: f32 = 0.3;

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
    focus_handle: FocusHandle,
    input: Entity<InputState>,
    _input_subscription: Subscription,
}

impl EventEmitter<VolumeFaderEvent> for VolumeFader {}

impl VolumeFader {
    pub fn new(
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
        value_db: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let scale = VolumeScale::mixer();
        let value_db = scale.normalize(value_db);
        let input =
            cx.new(|cx| InputState::new(window, cx).default_value(scale.format_box(value_db)));
        let input_subscription = cx.subscribe_in(&input, window, Self::on_input_event);
        Self {
            id: id.into(),
            label: label.into(),
            scale,
            value_db,
            height: px(DEFAULT_HEIGHT),
            dragging: false,
            track_bounds: None,
            focus_handle: cx.focus_handle().tab_stop(true),
            input,
            _input_subscription: input_subscription,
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

    pub fn set_value_db(&mut self, db: f32, window: &mut Window, cx: &mut Context<Self>) {
        let db = self.scale.normalize(db);
        let same = self.scale.is_neg_inf(db) && self.scale.is_neg_inf(self.value_db)
            || db == self.value_db;
        if !same {
            self.value_db = db;
            self.sync_input(window, cx);
            cx.notify();
        }
    }

    fn apply_pointer(
        &mut self,
        position: Point<Pixels>,
        emit_release: bool,
        window: &mut Window,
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
        self.sync_input(window, cx);
        cx.notify();
    }

    fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focus_handle.focus(window, cx);
        if event.click_count >= 2 {
            self.dragging = false;
            self.apply_key_value(self.scale.normalize(UNITY_DB), window, cx);
            return;
        }
        self.dragging = true;
        self.apply_pointer(event.position, false, window, cx);
    }

    fn on_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.dragging {
            self.apply_pointer(event.position, false, window, cx);
        }
    }

    fn on_mouse_up(&mut self, event: &MouseUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.dragging {
            self.apply_pointer(event.position, true, window, cx);
        }
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.modifiers.modified() {
            return;
        }
        let next = match event.keystroke.key.as_str() {
            "right" | "up" => self.scale.step_by(self.value_db, 1.0),
            "left" | "down" => self.scale.step_by(self.value_db, -1.0),
            "pageup" => self.scale.step_by(self.value_db, PAGE_STEPS),
            "pagedown" => self.scale.step_by(self.value_db, -PAGE_STEPS),
            "home" => self.scale.normalize(UNITY_DB),
            "end" => self.scale.normalize(self.scale.max_db),
            _ => return,
        };
        self.apply_key_value(next, window, cx);
        cx.stop_propagation();
    }

    fn on_scroll(&mut self, event: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        let delta = event.delta.pixel_delta(px(20.));
        // Linux turns Shift+wheel into a horizontal scroll.
        let axis = if delta.y != px(0.) { delta.y } else { delta.x };
        if axis == px(0.) {
            return;
        }
        let steps = if event.modifiers.shift {
            PAGE_STEPS
        } else {
            1.0
        };
        let signed = if axis > px(0.) { steps } else { -steps };
        let mut next = self.scale.step_by(self.value_db, signed);
        if !event.modifiers.shift {
            next = snap_wheel_db(self.scale, self.value_db, next);
        }
        self.apply_key_value(next, window, cx);
        cx.stop_propagation();
    }

    fn apply_key_value(&mut self, db: f32, window: &mut Window, cx: &mut Context<Self>) {
        let changed = self.scale.thumb_db(db) != self.scale.thumb_db(self.value_db)
            || self.scale.is_neg_inf(db) != self.scale.is_neg_inf(self.value_db);
        if !changed {
            return;
        }
        self.value_db = db;
        cx.emit(VolumeFaderEvent::Change(self.value_db));
        cx.emit(VolumeFaderEvent::Release(self.value_db));
        self.write_input(window, cx);
        cx.notify();
    }

    fn on_input_event(
        &mut self,
        state: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Change => {
                if let Some(db) = self.scale.parse_box(state.read(cx).value().as_ref()) {
                    self.apply_typed_value(db, false, window, cx);
                }
            }
            InputEvent::PressEnter { .. } | InputEvent::Blur => {
                if let Some(db) = self.scale.parse_box(state.read(cx).value().as_ref()) {
                    self.apply_typed_value(db, true, window, cx);
                }
                self.write_input(window, cx);
            }
            _ => {}
        }
    }

    fn apply_typed_value(
        &mut self,
        db: f32,
        emit_release: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let db = self.scale.normalize(db);
        let changed = self.scale.thumb_db(db) != self.scale.thumb_db(self.value_db)
            || self.scale.is_neg_inf(db) != self.scale.is_neg_inf(self.value_db);
        self.value_db = db;
        if changed {
            cx.emit(VolumeFaderEvent::Change(self.value_db));
        }
        if emit_release {
            cx.emit(VolumeFaderEvent::Release(self.value_db));
        }
        if emit_release {
            self.write_input(window, cx);
        }
        cx.notify();
    }

    fn sync_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.dragging && self.input.read(cx).focus_handle(cx).is_focused(window) {
            return;
        }
        self.write_input(window, cx);
    }

    fn write_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.scale.format_box(self.value_db);
        if self.input.read(cx).value().as_ref() != text {
            self.input.update(cx, |input, cx| {
                input.set_value(text, window, cx);
            });
        }
    }
}

/// Snap a plain-wheel result onto a nearby mark when the step moved toward it.
fn snap_wheel_db(scale: VolumeScale, current: f32, next: f32) -> f32 {
    let current_db = scale.thumb_db(current);
    let next_db = scale.thumb_db(next);
    for mark in FADER_MARKS_DB {
        let next_dist = (next_db - mark).abs();
        let current_dist = (current_db - mark).abs();
        if next_dist <= WHEEL_SNAP_DB + 1e-4 && next_dist < current_dist {
            return scale.normalize(mark);
        }
    }
    next
}

#[cfg(test)]
mod tests {
    use super::{snap_wheel_db, WHEEL_SNAP_DB};
    use crate::db::VolumeScale;

    #[test]
    fn plain_wheel_snaps_toward_marks() {
        let scale = VolumeScale::mixer();
        assert!((WHEEL_SNAP_DB - 0.3).abs() < 1e-6);
        assert!((snap_wheel_db(scale, -0.4, -0.3) - 0.0).abs() < 1e-5);
        assert!((snap_wheel_db(scale, -5.7, -5.8) + 6.0).abs() < 1e-5);
        assert!((snap_wheel_db(scale, -12.3, -12.2) + 12.0).abs() < 1e-5);
        assert!((snap_wheel_db(scale, -39.7, -39.8) + 40.0).abs() < 1e-5);
    }

    #[test]
    fn plain_wheel_leaves_marks_and_skips_far_values() {
        let scale = VolumeScale::mixer();
        assert!((snap_wheel_db(scale, 0.0, -0.1) + 0.1).abs() < 1e-5);
        assert!((snap_wheel_db(scale, -0.2, -0.3) + 0.3).abs() < 1e-5);
        assert!((snap_wheel_db(scale, -1.0, -0.9) + 0.9).abs() < 1e-5);
        assert!((snap_wheel_db(scale, -6.0, -5.9) + 5.9).abs() < 1e-5);
    }
}

impl Render for VolumeFader {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let focused = self.focus_handle.is_focused(window);
        let focus_ring = theme.ring.alpha(FOCUS_RING_OPACITY);
        let fraction = self.scale.fraction(self.value_db);
        let entity = cx.entity().clone();
        let track_h = self.height;
        let fill_h = px((f32::from(track_h) - THUMB_HEIGHT) * fraction + THUMB_HEIGHT / 2.0);
        let thumb_bottom = px((f32::from(track_h) - THUMB_HEIGHT) * fraction);
        let mark_bottoms: Vec<Pixels> = FADER_MARKS_DB
            .iter()
            .map(|db| px((f32::from(track_h) - 1.0) * self.scale.fraction(*db)))
            .collect();

        div()
            .id(self.id.clone())
            .flex()
            .flex_col()
            .items_center()
            .gap_1()
            .when(!self.label.is_empty(), |this| {
                this.child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(self.label.clone()),
                )
            })
            .child(
                div()
                    .id(SharedString::from(format!("{}-wheel", self.id)))
                    .flex()
                    .items_start()
                    .gap_1()
                    .on_scroll(cx.listener(Self::on_scroll))
                    .child(
                        div()
                            .id(SharedString::from(format!("{}-track", self.id)))
                            .track_focus(&self.focus_handle)
                            .relative()
                            .w(px(TRACK_HIT_WIDTH))
                            .h(track_h)
                            .cursor_pointer()
                            .on_key_down(cx.listener(Self::on_key_down))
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
                                    .left(px((TRACK_HIT_WIDTH - TRACK_WIDTH) / 2.0))
                                    .top_0()
                                    .w(px(TRACK_WIDTH))
                                    .h_full()
                                    .rounded_full()
                                    .bg(theme.muted),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .left(px((TRACK_HIT_WIDTH - TRACK_WIDTH) / 2.0))
                                    .bottom_0()
                                    .w(px(TRACK_WIDTH))
                                    .h(fill_h)
                                    .rounded_full()
                                    .bg(theme.blue),
                            )
                            .children(mark_bottoms.into_iter().map(|bottom| {
                                div()
                                    .absolute()
                                    .left(px(1.0))
                                    .bottom(bottom)
                                    .w(px(TRACK_HIT_WIDTH - 2.0))
                                    .h(px(1.0))
                                    .bg(theme.muted_foreground)
                            }))
                            .when(focused, |this| {
                                this.child(
                                    div()
                                        .absolute()
                                        .left(px((TRACK_HIT_WIDTH - FOCUS_RING_WIDTH) / 2.0))
                                        .top_0()
                                        .w(px(FOCUS_RING_WIDTH))
                                        .h_full()
                                        .rounded_md()
                                        .border_1()
                                        .border_color(focus_ring),
                                )
                            })
                            .child(
                                div()
                                    .absolute()
                                    .left(px((TRACK_HIT_WIDTH - THUMB_WIDTH) / 2.0))
                                    .bottom(thumb_bottom)
                                    .w(px(THUMB_WIDTH))
                                    .h(px(THUMB_HEIGHT))
                                    .rounded_sm()
                                    .bg(theme.background)
                                    .border_1()
                                    .border_color(if focused {
                                        theme.ring
                                    } else {
                                        theme.foreground
                                    }),
                            ),
                    )
                    .child(
                        div()
                            .w(px(INPUT_WIDTH))
                            .child(Input::new(&self.input).small()),
                    ),
            )
    }
}

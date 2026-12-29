//! Vertical volume fader with a linked numeric box.

use gpui_kit::base::ElementExt;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::ActiveTheme;
use gpui_kit::component::Sizable as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::db::VolumeScale;
use crate::scale::{scaled, scaled_px, GAP_1, INPUT_SM, TEXT_SM, TEXT_XS};

const TRACK_WIDTH: f32 = 6.0;
const THUMB_WIDTH: f32 = 20.0;
const THUMB_HEIGHT: f32 = 12.0;
pub(crate) const TRACK_HIT_WIDTH: f32 = 28.0;
pub(crate) const INPUT_WIDTH: f32 = 44.0;
const DEFAULT_HEIGHT: f32 = 160.0;

const PAGE_STEPS: f32 = 10.0;
const FOCUS_RING_WIDTH: f32 = 22.0;
const FOCUS_RING_OPACITY: f32 = 0.5;
const UNITY_DB: f32 = 0.0;
const FADER_MARKS_DB: [f32; 4] = [0.0, -6.0, -12.0, -40.0];
const DRAG_SNAP_AT_ZERO_DB: f32 = 1.0;
const DRAG_SNAP_AT_MINUS_40_DB: f32 = 6.0;
const DRAG_SNAP_INTERP_SPAN_DB: f32 = 40.0;

/// Events from a [`VolumeFader`].
#[derive(Clone, Copy, Debug)]
pub enum VolumeFaderEvent {
    Change(f32),
    Release(f32),
}

/// Drag token so pointer motion continues after the track loses hover.
#[derive(Clone)]
struct FaderDrag {
    id: SharedString,
}

impl Render for FaderDrag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

/// Single vertical fader. `-inf` sits at the bottom of the travel.
pub struct VolumeFader {
    id: SharedString,
    label: SharedString,
    scale: VolumeScale,
    value_db: f32,
    height: Pixels,
    input_width: Pixels,
    ui_scale: f32,
    box_below: bool,
    hide_box: bool,
    disabled: bool,
    marks_db: Vec<f32>,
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
            input_width: px(INPUT_WIDTH),
            ui_scale: 1.0,
            box_below: false,
            hide_box: false,
            disabled: false,
            marks_db: FADER_MARKS_DB.to_vec(),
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

    /// Rewrite the numeric box from the current scale. Call after [`Self::scale`].
    pub fn sync_box(mut self, window: &mut Window, cx: &mut Context<Self>) -> Self {
        self.write_input(window, cx);
        self
    }

    pub fn height(mut self, height: Pixels) -> Self {
        self.height = height;
        self
    }

    /// Window scale. Pixel constants stay the size at scale 1.
    pub fn set_ui_scale(&mut self, scale: f32, _cx: &mut Context<Self>) {
        // The strip re-renders on resize. A child notify would dirty every
        // fader again on the same frame.
        if (self.ui_scale - scale).abs() > f32::EPSILON {
            self.ui_scale = scale;
        }
    }

    /// Width of the numeric box beside or below the slider.
    pub fn input_width(mut self, width: Pixels) -> Self {
        self.input_width = width;
        self
    }

    /// Place the numeric box under the slider instead of beside it.
    pub fn box_below(mut self) -> Self {
        self.box_below = true;
        self
    }

    /// Draw only the slider. The strip places the numeric box itself.
    pub fn hide_box(mut self) -> Self {
        self.hide_box = true;
        self
    }

    /// Replace the tick marks drawn on the track.
    pub fn marks(mut self, marks_db: &[f32]) -> Self {
        self.marks_db = marks_db.to_vec();
        self
    }

    /// Ignore pointer, wheel, and keyboard input.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Update whether the fader accepts input.
    pub fn set_disabled(&mut self, disabled: bool, cx: &mut Context<Self>) {
        if self.disabled != disabled {
            self.disabled = disabled;
            if disabled {
                self.dragging = false;
            }
            cx.notify();
        }
    }

    pub fn input(&self) -> Entity<InputState> {
        self.input.clone()
    }

    pub fn handle_scroll(
        &mut self,
        event: &ScrollEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.disabled {
            return;
        }
        self.on_scroll(event, window, cx);
    }

    pub fn value_db(&self) -> f32 {
        self.value_db
    }

    pub fn is_dragging(&self) -> bool {
        self.dragging
    }

    pub fn set_value_db(&mut self, db: f32, window: &mut Window, cx: &mut Context<Self>) {
        if self.dragging {
            return;
        }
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
        snap: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(bounds) = self.track_bounds else {
            return;
        };
        let height: f32 = bounds.size.height.into();
        let y: f32 = (position.y - bounds.origin.y).into();
        let mut db = self.scale.db_from_track_y(y, height);
        if snap {
            db = snap_drag_db(self.scale, db);
        }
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
        if self.disabled {
            return;
        }
        self.focus_handle.focus(window, cx);
        if event.click_count >= 2 {
            self.dragging = false;
            self.apply_key_value(self.scale.normalize(UNITY_DB), window, cx);
            return;
        }
        self.dragging = true;
        self.apply_pointer(event.position, false, !event.modifiers.shift, window, cx);
    }

    fn on_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.dragging {
            self.apply_pointer(event.position, false, !event.modifiers.shift, window, cx);
        }
    }

    fn on_mouse_up(&mut self, event: &MouseUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.dragging {
            self.apply_pointer(event.position, true, !event.modifiers.shift, window, cx);
        }
    }

    fn on_drag_move(
        &mut self,
        event: &DragMoveEvent<FaderDrag>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.disabled || event.drag(cx).id != self.id {
            return;
        }
        self.dragging = true;
        self.apply_pointer(
            event.event.position,
            false,
            !event.event.modifiers.shift,
            window,
            cx,
        );
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.disabled || event.keystroke.modifiers.modified() {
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
        if self.disabled {
            return;
        }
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
        let next = self.scale.step_by(self.value_db, signed);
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
        if self.disabled {
            return;
        }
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

/// Snap range grows linearly from 1 dB at 0 dB to 6 dB at -40 dB.
fn drag_snap_range_db(mark: f32) -> f32 {
    let t = ((-mark) / DRAG_SNAP_INTERP_SPAN_DB).clamp(0.0, 1.0);
    DRAG_SNAP_AT_ZERO_DB + t * (DRAG_SNAP_AT_MINUS_40_DB - DRAG_SNAP_AT_ZERO_DB)
}

/// Snap a dragged fader value onto a nearby mark.
fn snap_drag_db(scale: VolumeScale, db: f32) -> f32 {
    if scale.is_neg_inf(db) {
        return db;
    }
    let thumb = scale.thumb_db(db);
    let mut best: Option<(f32, f32)> = None;
    for mark in FADER_MARKS_DB {
        let dist = (thumb - mark).abs();
        if dist <= drag_snap_range_db(mark) + 1e-4 {
            if best.map(|(_, best_dist)| dist < best_dist).unwrap_or(true) {
                best = Some((mark, dist));
            }
        }
    }
    match best {
        Some((mark, _)) => scale.normalize(mark),
        None => db,
    }
}

#[cfg(test)]
mod tests {
    use super::{drag_snap_range_db, snap_drag_db};
    use crate::db::VolumeScale;

    #[test]
    fn drag_snap_ranges_interpolate_by_mark() {
        assert!((drag_snap_range_db(0.0) - 1.0).abs() < 1e-5);
        assert!((drag_snap_range_db(-6.0) - 1.75).abs() < 1e-5);
        assert!((drag_snap_range_db(-12.0) - 2.5).abs() < 1e-5);
        assert!((drag_snap_range_db(-40.0) - 6.0).abs() < 1e-5);
    }

    #[test]
    fn drag_snaps_within_mark_range() {
        let scale = VolumeScale::mixer();
        assert!((snap_drag_db(scale, -1.0) - 0.0).abs() < 1e-5);
        assert!((snap_drag_db(scale, 0.9) - 0.0).abs() < 1e-5);
        assert!((snap_drag_db(scale, -7.7) + 6.0).abs() < 1e-5);
        assert!((snap_drag_db(scale, -14.5) + 12.0).abs() < 1e-5);
        assert!((snap_drag_db(scale, -34.0) + 40.0).abs() < 1e-5);
        assert!((snap_drag_db(scale, -46.0) + 40.0).abs() < 1e-5);
    }

    #[test]
    fn drag_skips_outside_mark_range_and_inf() {
        let scale = VolumeScale::mixer();
        assert!((snap_drag_db(scale, -1.1) + 1.1).abs() < 1e-5);
        assert!((snap_drag_db(scale, 1.1) - 1.1).abs() < 1e-5);
        assert!((snap_drag_db(scale, -7.8) + 7.8).abs() < 1e-5);
        assert!((snap_drag_db(scale, -33.9) + 33.9).abs() < 1e-5);
        assert!(snap_drag_db(scale, f32::NEG_INFINITY).is_infinite());
    }
}

impl Render for VolumeFader {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let focused = self.focus_handle.is_focused(window);
        let focus_ring = theme.ring.alpha(FOCUS_RING_OPACITY);
        let fraction = self.scale.fraction(self.value_db);
        let entity = cx.entity().clone();
        let scale = self.ui_scale;
        let track_h = scaled_px(self.height, scale);
        let thumb_h = THUMB_HEIGHT * scale;
        let fill_h = px((f32::from(track_h) - thumb_h) * fraction + thumb_h / 2.0);
        let thumb_bottom = px((f32::from(track_h) - thumb_h) * fraction);
        let mark_bottoms: Vec<Pixels> = self
            .marks_db
            .iter()
            .map(|db| px((f32::from(track_h) - scale) * self.scale.fraction(*db)))
            .collect();

        let track = div().id(SharedString::from(format!("{}-track", self.id)));
        let track = track
            .when(!self.disabled, |this| this.track_focus(&self.focus_handle))
            .relative()
            .w(scaled(TRACK_HIT_WIDTH, scale))
            .h(track_h)
            .when(!self.disabled, |this| {
                this.cursor_pointer()
                    .on_key_down(cx.listener(Self::on_key_down))
                    .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
                    .on_mouse_move(cx.listener(Self::on_mouse_move))
                    .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
                    .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            })
            .when(!self.disabled, |this| {
                this.on_drag(
                    FaderDrag {
                        id: self.id.clone(),
                    },
                    |drag, _, _, cx| {
                        cx.stop_propagation();
                        cx.new(|_| drag.clone())
                    },
                )
                .on_drag_move(cx.listener(Self::on_drag_move))
            })
            .on_prepaint(move |bounds, _, cx| {
                entity.update(cx, |this, _| {
                    this.track_bounds = Some(bounds);
                });
            })
            .child(
                div()
                    .absolute()
                    .left(scaled((TRACK_HIT_WIDTH - TRACK_WIDTH) / 2.0, scale))
                    .top_0()
                    .w(scaled(TRACK_WIDTH, scale))
                    .h_full()
                    .rounded_full()
                    .bg(theme.muted),
            )
            .child(
                div()
                    .absolute()
                    .left(scaled((TRACK_HIT_WIDTH - TRACK_WIDTH) / 2.0, scale))
                    .bottom_0()
                    .w(scaled(TRACK_WIDTH, scale))
                    .h(fill_h)
                    .rounded_full()
                    .bg(theme.blue),
            )
            .children(mark_bottoms.into_iter().map(|bottom| {
                div()
                    .absolute()
                    .left(scaled(1.0, scale))
                    .bottom(bottom)
                    .w(scaled(TRACK_HIT_WIDTH - 2.0, scale))
                    .h(scaled(1.0, scale))
                    .bg(theme.ring)
            }))
            .when(focused, |this| {
                this.child(
                    div()
                        .absolute()
                        .left(scaled((TRACK_HIT_WIDTH - FOCUS_RING_WIDTH) / 2.0, scale))
                        .top_0()
                        .w(scaled(FOCUS_RING_WIDTH, scale))
                        .h_full()
                        .rounded_md()
                        .border_1()
                        .border_color(focus_ring),
                )
            })
            .child(
                div()
                    .absolute()
                    .left(scaled((TRACK_HIT_WIDTH - THUMB_WIDTH) / 2.0, scale))
                    .bottom(thumb_bottom)
                    .w(scaled(THUMB_WIDTH, scale))
                    .h(scaled(THUMB_HEIGHT, scale))
                    .rounded_sm()
                    .bg(theme.background)
                    .border_1()
                    .border_color(if focused {
                        theme.ring
                    } else {
                        theme.foreground
                    }),
            );
        let input = div().w(scaled_px(self.input_width, scale)).child(
            Input::new(&self.input)
                .small()
                .h(scaled(INPUT_SM, scale))
                .text_size(scaled(TEXT_SM, scale))
                .disabled(self.disabled),
        );
        let controls = if self.hide_box {
            div()
                .id(SharedString::from(format!("{}-wheel", self.id)))
                .on_scroll(cx.listener(Self::on_scroll))
                .child(track)
                .into_any_element()
        } else if self.box_below {
            div()
                .id(SharedString::from(format!("{}-wheel", self.id)))
                .flex()
                .flex_col()
                .items_center()
                .gap(scaled(GAP_1, scale))
                .on_scroll(cx.listener(Self::on_scroll))
                .child(track)
                .child(input)
                .into_any_element()
        } else {
            div()
                .id(SharedString::from(format!("{}-wheel", self.id)))
                .flex()
                .items_start()
                .gap(scaled(GAP_1, scale))
                .on_scroll(cx.listener(Self::on_scroll))
                .child(track)
                .child(input)
                .into_any_element()
        };

        div()
            .id(self.id.clone())
            .flex()
            .flex_col()
            .items_center()
            .gap(scaled(GAP_1, scale))
            .when(self.disabled, |this| this.opacity(0.55))
            .when(!self.label.is_empty(), |this| {
                this.child(
                    div()
                        .text_size(scaled(TEXT_XS, scale))
                        .whitespace_nowrap()
                        .text_color(theme.muted_foreground)
                        .child(self.label.clone()),
                )
            })
            .child(controls)
    }
}

//! Horizontal stereo balance, -100..100 with a center detent.

use gpui_kit::base::ElementExt;
use gpui_kit::component::ActiveTheme;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::scale::{scaled, GAP_1, TEXT_XS};

const TRACK_WIDTH: f32 = 89.0;
const TRACK_HEIGHT: f32 = 4.0;
const THUMB_SIZE: f32 = 8.0;
const TRACK_HIT_HEIGHT: f32 = 12.0;
const LABEL_LINE_HEIGHT: f32 = 12.0;
/// Label, track, readout, and the two 4 px gaps between them.
pub(crate) const BALANCE_HEIGHT: f32 =
    LABEL_LINE_HEIGHT + 4.0 + TRACK_HIT_HEIGHT + 4.0 + LABEL_LINE_HEIGHT;
const BALANCE_MIN: i16 = -100;
const BALANCE_MAX: i16 = 100;
const WHEEL_STEP: i16 = 1;
const WHEEL_SHIFT_STEP: i16 = 10;

/// Events from a [`BalanceControl`].
#[derive(Clone, Copy, Debug)]
pub enum BalanceEvent {
    Change(i16),
}

/// Horizontal −100…100 control. Stereo strips use it as balance; output
/// strips use it as pan, including after a pair is split to mono.
pub struct BalanceControl {
    id: SharedString,
    label: SharedString,
    value: i16,
    dragging: bool,
    disabled: bool,
    ui_scale: f32,
    track_bounds: Option<Bounds<Pixels>>,
    focus_handle: FocusHandle,
}

impl EventEmitter<BalanceEvent> for BalanceControl {}

impl BalanceControl {
    pub fn new(id: impl Into<SharedString>, value: i16, cx: &mut Context<Self>) -> Self {
        Self {
            id: id.into(),
            label: "Balance".into(),
            value: clamp_balance(value),
            dragging: false,
            disabled: false,
            ui_scale: 1.0,
            track_bounds: None,
            focus_handle: cx.focus_handle().tab_stop(true),
        }
    }

    /// Replace the caption above the track. Output strips use `Pan`.
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = label.into();
        self
    }

    pub fn value(&self) -> i16 {
        self.value
    }

    pub fn is_dragging(&self) -> bool {
        self.dragging
    }

    pub fn set_ui_scale(&mut self, scale: f32, _cx: &mut Context<Self>) {
        if (self.ui_scale - scale).abs() > f32::EPSILON {
            self.ui_scale = scale;
        }
    }

    pub fn set_disabled(&mut self, disabled: bool, cx: &mut Context<Self>) {
        if self.disabled != disabled {
            self.disabled = disabled;
            if disabled {
                self.dragging = false;
            }
            cx.notify();
        }
    }

    pub fn set_value(&mut self, value: i16, cx: &mut Context<Self>) {
        let value = clamp_balance(value);
        if value != self.value {
            self.value = value;
            cx.emit(BalanceEvent::Change(self.value));
            cx.notify();
        }
    }

    fn apply_pointer(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(bounds) = self.track_bounds else {
            return;
        };
        let width: f32 = bounds.size.width.into();
        if width <= 0.0 {
            return;
        }
        let x: f32 = (position.x - bounds.origin.x).into();
        let frac = (x / width).clamp(0.0, 1.0);
        let value = (BALANCE_MIN as f32 + frac * (BALANCE_MAX - BALANCE_MIN) as f32).round() as i16;
        self.set_value(value, cx);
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
            self.set_value(0, cx);
            return;
        }
        self.dragging = true;
        self.apply_pointer(event.position, cx);
    }

    fn on_mouse_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.dragging {
            self.apply_pointer(event.position, cx);
        }
    }

    fn on_mouse_up(&mut self, _: &MouseUpEvent, _: &mut Window, _: &mut Context<Self>) {
        self.dragging = false;
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.disabled || event.keystroke.modifiers.modified() {
            return;
        }
        let next = match event.keystroke.key.as_str() {
            "left" | "down" => self.value.saturating_sub(1),
            "right" | "up" => self.value.saturating_add(1),
            "home" => 0,
            "end" if self.value < 0 => BALANCE_MIN,
            "end" => BALANCE_MAX,
            _ => return,
        };
        self.set_value(next, cx);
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
        self.focus_handle.focus(window, cx);
        let step = if event.modifiers.shift {
            WHEEL_SHIFT_STEP
        } else {
            WHEEL_STEP
        };
        // Wheel up moves right; wheel down moves left.
        let signed = if axis > px(0.) { step } else { -step };
        self.set_value(self.value.saturating_add(signed), cx);
        cx.stop_propagation();
    }
}

impl Render for BalanceControl {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let focused = self.focus_handle.is_focused(window);
        let frac = (self.value - BALANCE_MIN) as f32 / (BALANCE_MAX - BALANCE_MIN) as f32;
        let scale = self.ui_scale;
        let thumb_left = scaled((TRACK_WIDTH - THUMB_SIZE) * frac, scale);
        let entity = cx.entity().clone();
        let readout = format_balance(self.value);

        div()
            .id(self.id.clone())
            .flex()
            .flex_col()
            .items_center()
            .gap(scaled(GAP_1, scale))
            .when(self.disabled, |this| this.opacity(0.55))
            .on_scroll(cx.listener(Self::on_scroll))
            .child(
                div()
                    .text_size(scaled(TEXT_XS, scale))
                    .whitespace_nowrap()
                    .line_height(scaled(LABEL_LINE_HEIGHT, scale))
                    .text_color(theme.muted_foreground)
                    .child(self.label.clone()),
            )
            .child(
                div()
                    .id(SharedString::from(format!("{}-track", self.id)))
                    .track_focus(&self.focus_handle)
                    .relative()
                    .w(scaled(TRACK_WIDTH, scale))
                    .h(scaled(TRACK_HIT_HEIGHT, scale))
                    .cursor_pointer()
                    .when(focused, |this| {
                        this.rounded_md()
                            .border_1()
                            .border_color(theme.ring.alpha(0.5))
                    })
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
                            .left_0()
                            .top(scaled((TRACK_HIT_HEIGHT - TRACK_HEIGHT) / 2.0, scale))
                            .w_full()
                            .h(scaled(TRACK_HEIGHT, scale))
                            .rounded_full()
                            .bg(theme.muted),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(scaled(TRACK_WIDTH / 2.0, scale))
                            .top(scaled((TRACK_HIT_HEIGHT - THUMB_SIZE) / 2.0, scale))
                            .w(scaled(1.0, scale))
                            .h(scaled(THUMB_SIZE, scale))
                            .bg(theme.muted_foreground),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(thumb_left)
                            .top(scaled((TRACK_HIT_HEIGHT - THUMB_SIZE) / 2.0, scale))
                            .w(scaled(THUMB_SIZE, scale))
                            .h(scaled(THUMB_SIZE, scale))
                            .rounded_full()
                            .bg(theme.primary)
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
                    .text_size(scaled(TEXT_XS, scale))
                    .whitespace_nowrap()
                    .line_height(scaled(LABEL_LINE_HEIGHT, scale))
                    .text_color(theme.foreground)
                    .child(readout),
            )
    }
}

pub fn clamp_balance(value: i16) -> i16 {
    value.clamp(BALANCE_MIN, BALANCE_MAX)
}

pub fn format_balance(value: i16) -> String {
    if value < 0 {
        format!("L{}", -value)
    } else if value > 0 {
        format!("R{value}")
    } else {
        "C".to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::{clamp_balance, format_balance};

    #[test]
    fn clamp_and_format_balance() {
        assert_eq!(clamp_balance(-140), -100);
        assert_eq!(clamp_balance(140), 100);
        assert_eq!(format_balance(0), "C");
        assert_eq!(format_balance(-12), "L12");
        assert_eq!(format_balance(8), "R8");
    }

    #[test]
    fn wheel_steps_clamp_to_range() {
        assert_eq!(clamp_balance(0 + 1), 1);
        assert_eq!(clamp_balance(0 - 1), -1);
        assert_eq!(clamp_balance(5 + 10), 15);
        assert_eq!(clamp_balance(-5 - 10), -15);
        assert_eq!(clamp_balance(95 + 10), 100);
        assert_eq!(clamp_balance(-95 - 10), -100);
    }
}

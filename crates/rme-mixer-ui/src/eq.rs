//! EQ pop-out for one UCX II strip. Fake local state only.

use gpui_kit::base::Selectable;
use gpui_kit::component::button::Button;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::Sizable as _;
use gpui_kit::*;

use crate::strip::StripCategory;

const LOWCUT_SLOPES: [&str; 4] = ["6 dB/o", "12 dB/o", "18 dB/o", "24 dB/o"];

/// Local EQ editor shown in the strip EQ pop-out.
pub struct EqPanel {
    id: SharedString,
    category: StripCategory,
    lowcut: bool,
    lowcut_slope: usize,
    lowcut_freq: i16,
}

impl EqPanel {
    pub fn new(id: impl Into<SharedString>, category: StripCategory) -> Self {
        Self {
            id: id.into(),
            category,
            lowcut: false,
            lowcut_slope: 1,
            lowcut_freq: 80,
        }
    }
}

impl Render for EqPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let id = self.id.clone();
        let mut body = div().flex().flex_col().gap_2();

        for line in ["EQ enable", "Plot", "Band 1/2/3"] {
            body = body.child(div().text_xs().child(line));
        }

        if self.category.has_lowcut() {
            body = body
                .child(
                    Switch::new(SharedString::from(format!("{id}-lowcut")))
                        .small()
                        .label("Low Cut")
                        .checked(self.lowcut)
                        .on_change(cx.listener(|this, checked, _, cx| {
                            this.lowcut = *checked;
                            cx.notify();
                        })),
                )
                .child(
                    div()
                        .flex()
                        .gap_1()
                        .children(LOWCUT_SLOPES.iter().enumerate().map(|(index, name)| {
                            Button::new(SharedString::from(format!("{id}-slope-{index}")))
                                .small()
                                .label(*name)
                                .selected(self.lowcut_slope == index)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.lowcut_slope = index;
                                    cx.notify();
                                }))
                        })),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(
                            Button::new(SharedString::from(format!("{id}-freq-down")))
                                .small()
                                .label("−")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.lowcut_freq = (this.lowcut_freq - 10).max(20);
                                    cx.notify();
                                })),
                        )
                        .child(div().text_xs().child(format!("{} Hz", self.lowcut_freq)))
                        .child(
                            Button::new(SharedString::from(format!("{id}-freq-up")))
                                .small()
                                .label("+")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.lowcut_freq = (this.lowcut_freq + 10).min(500);
                                    cx.notify();
                                })),
                        ),
                );
        }

        body.child(
            div()
                .text_xs()
                .child("Stub for this review. EQ bands come later."),
        )
    }
}

//! Visual review harness for reusable volume / fader controls and strip shells.

use std::time::Duration;

use gpui_kit::component::label::Label;
use gpui_kit::component::radio::RadioGroup;
use gpui_kit::component::select::{SearchableVec, Select, SelectEvent, SelectState};
use gpui_kit::component::{ActiveTheme, IndexPath, Sizable as _, Theme, ThemeMode};
use gpui_kit::*;
use rme_mixer_ui::{
    window_scale, ChannelStrip, ChannelStripEvent, StripCategory, VolumeScale, BASE_REM_PX,
    UI_TEST_DESIGN_HEIGHT, UI_TEST_DESIGN_WIDTH,
};

const SUBMIX_DESTINATIONS: &[&str] = &[
    "Analog 1/2",
    "Analog 3/4",
    "Analog 5/6",
    "Phones 7/8",
    "SPDIF",
    "ADAT 1/2",
    "ADAT 3/4",
    "ADAT 5/6",
    "ADAT 7/8",
];

struct StripSpec {
    id: &'static str,
    category: StripCategory,
    left: &'static str,
    right: &'static str,
    stereo: bool,
    left_db: f32,
    right_db: f32,
}

const STRIPS: &[StripSpec] = &[
    StripSpec {
        id: "in-mic",
        category: StripCategory::InputMicLine,
        left: "Mic/Line 1",
        right: "Mic/Line 2",
        stereo: false,
        left_db: 0.0,
        right_db: 0.0,
    },
    StripSpec {
        id: "in-inst",
        category: StripCategory::InputInstLine,
        left: "Inst/Line 3",
        right: "Inst/Line 4",
        stereo: true,
        left_db: -6.0,
        right_db: -6.0,
    },
    StripSpec {
        id: "in-analog",
        category: StripCategory::InputAnalog,
        left: "Analog 5",
        right: "Analog 6",
        stereo: true,
        left_db: 0.0,
        right_db: 0.0,
    },
    StripSpec {
        id: "in-digital",
        category: StripCategory::InputDigital,
        left: "SPDIF L",
        right: "SPDIF R",
        stereo: true,
        left_db: -12.0,
        right_db: -12.0,
    },
    StripSpec {
        id: "playback",
        category: StripCategory::Playback,
        left: "Analog 1",
        right: "Analog 2",
        stereo: true,
        left_db: -3.0,
        right_db: -3.0,
    },
    StripSpec {
        id: "out-analog",
        category: StripCategory::OutputAnalog,
        left: "Analog 1",
        right: "Analog 2",
        stereo: true,
        left_db: 0.0,
        right_db: 0.0,
    },
    StripSpec {
        id: "out-phones",
        category: StripCategory::OutputPhones,
        left: "Phones 7",
        right: "Phones 8",
        stereo: true,
        left_db: f32::NEG_INFINITY,
        right_db: f32::NEG_INFINITY,
    },
    StripSpec {
        id: "out-digital",
        category: StripCategory::OutputDigital,
        left: "ADAT 1",
        right: "ADAT 2",
        stereo: true,
        left_db: -9.0,
        right_db: -9.0,
    },
];

struct UiTest {
    strips: Vec<Entity<ChannelStrip>>,
    submix: Entity<SelectState<SearchableVec<&'static str>>>,
    submix_name: SharedString,
    status: SharedString,
    tick: f32,
    ui_scale: f32,
    _subscriptions: Vec<Subscription>,
    _meter_task: Task<()>,
}

impl UiTest {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let strips: Vec<Entity<ChannelStrip>> = STRIPS
            .iter()
            .map(|spec| {
                cx.new(|cx| {
                    ChannelStrip::new(
                        spec.id,
                        spec.category,
                        spec.left,
                        spec.right,
                        spec.stereo,
                        spec.left_db,
                        spec.right_db,
                        window,
                        cx,
                    )
                })
            })
            .collect();

        let subscriptions: Vec<_> = strips
            .iter()
            .enumerate()
            .map(|(index, strip)| {
                cx.subscribe(strip, move |this, _, event: &ChannelStripEvent, cx| {
                    match event {
                        ChannelStripEvent::Selected => {
                            for (i, other) in this.strips.iter().enumerate() {
                                other.update(cx, |strip, cx| strip.set_selected(i == index, cx));
                            }
                            this.status =
                                format!("selected  {}", STRIPS[index].category.label()).into();
                        }
                        ChannelStripEvent::Mute(on) => {
                            this.status = format!(
                                "mute  {}  {}",
                                STRIPS[index].category.label(),
                                if *on { "on" } else { "off" }
                            )
                            .into();
                        }
                        ChannelStripEvent::Solo(on) => {
                            this.status = format!(
                                "solo  {}  {}",
                                STRIPS[index].category.label(),
                                if *on { "on" } else { "off" }
                            )
                            .into();
                        }
                        ChannelStripEvent::Popout(kind) => {
                            this.status = match kind {
                                Some(kind) => format!(
                                    "pop-out  {}  {}",
                                    STRIPS[index].category.label(),
                                    kind.title()
                                )
                                .into(),
                                None => {
                                    format!("pop-out  {}  closed", STRIPS[index].category.label())
                                        .into()
                                }
                            };
                        }
                        ChannelStripEvent::Edited => {}
                    }
                    cx.notify();
                })
            })
            .collect();

        let submix = cx.new(|cx| {
            SelectState::new(
                SearchableVec::new(SUBMIX_DESTINATIONS.to_vec()),
                Some(IndexPath::default()),
                window,
                cx,
            )
        });
        let submix_observe = cx.subscribe(&submix, |this, _, event, cx| {
            let SelectEvent::Confirm(value) = event;
            if let Some(name) = value {
                this.submix_name = (*name).into();
                this.status = format!("submix  {name}").into();
                cx.notify();
            }
        });

        let meter_task = cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(50))
                .await;
            if this
                .update(cx, |this, cx| {
                    this.tick += 0.12;
                    this.push_fake_meters(cx);
                })
                .is_err()
            {
                break;
            }
        });

        let mut subscriptions = subscriptions;
        subscriptions.push(submix_observe);

        Self {
            strips,
            submix,
            submix_name: SUBMIX_DESTINATIONS[0].into(),
            status: "Click a strip to select it. M mute, S solo. Output strips show Pan. ⚙ opens Settings; EQ has the 3-band EQ, plot, and Low Cut; D has Dynamics and Auto Level.".into(),
            tick: 0.0,
            ui_scale: 0.0,
            _subscriptions: subscriptions,
            _meter_task: meter_task,
        }
    }

    fn push_fake_meters(&mut self, cx: &mut Context<Self>) {
        let t = self.tick;
        for (i, strip) in self.strips.iter().enumerate() {
            let phase = i as f32 * 0.4;
            strip.update(cx, |strip, cx| {
                strip.set_peaks(bounce(-12.0, t, phase), bounce(-18.0, t, phase + 1.1), cx);
            });
        }
        if let Some(phones) = self.strips.get(6) {
            phones.update(cx, |strip, cx| {
                strip.set_peaks(f32::NEG_INFINITY, bounce(-24.0, t, 0.7), cx);
            });
        }
        cx.notify();
    }
}

fn bounce(base: f32, t: f32, phase: f32) -> f32 {
    (base + 5.0 * (t + phase).sin()).clamp(-64.5, 6.0)
}

impl Render for UiTest {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let scale = window_scale(
            window.viewport_size(),
            UI_TEST_DESIGN_WIDTH,
            UI_TEST_DESIGN_HEIGHT,
        );
        if (self.ui_scale - scale).abs() > f32::EPSILON {
            self.ui_scale = scale;
            window.set_rem_size(px(BASE_REM_PX * scale));
            for strip in &self.strips {
                strip.update(cx, |strip, cx| strip.set_ui_scale(scale, cx));
            }
        }
        let theme = cx.theme();
        let scale = VolumeScale::mixer();
        let theme_index = if theme.is_dark() { 1 } else { 0 };

        div()
            .flex()
            .flex_col()
            .size_full()
            .gap_4()
            .p_4()
            .bg(theme.background)
            .text_color(theme.foreground)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(Label::new("Theme"))
                    .child(
                        RadioGroup::horizontal("theme")
                            .children(["Light", "Dark"])
                            .selected_index(Some(theme_index))
                            .on_change(cx.listener(|_, index: &usize, window, cx| {
                                let mode = if *index == 1 {
                                    ThemeMode::Dark
                                } else {
                                    ThemeMode::Light
                                };
                                Theme::change(mode, Some(window), cx);
                                cx.notify();
                            })),
                    ),
            )
            .child(Label::new("ui-test — channel strip shells"))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(Label::new("Submix"))
                    .child(Select::new(&self.submix).small())
                    .child(
                        Label::new(format!(
                            "Input and playback faders address {}.",
                            self.submix_name
                        ))
                        .text_color(theme.muted_foreground),
                    ),
            )
            .child(
                Label::new(format!(
                    "Range {:+.1} … {:+.1} dB, step {:.1} dB, floor −{:.0} dB reads as -inf. One strip per UCX II category. No live MIDI.",
                    scale.min_db, scale.max_db, scale.step_db, -scale.neg_inf_db
                ))
                .text_color(theme.muted_foreground),
            )
            .child(
                div()
                    .id("strip-row")
                    .flex()
                    .gap_3()
                    .items_start()
                    .overflow_x_scroll()
                    .children(self.strips.iter().cloned()),
            )
            .child(Label::new(self.status.clone()).text_color(theme.muted_foreground))
    }
}

fn main() {
    application().with_assets(assets::Assets).run(|cx| {
        init(cx);

        let bounds = Bounds::centered(None, size(px(1480.), px(760.)), cx);
        open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("ui-test".into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            cx,
            |window, cx| cx.new(|cx| UiTest::new(window, cx)),
        )
        .detach_and_log_err(cx);
    });
}

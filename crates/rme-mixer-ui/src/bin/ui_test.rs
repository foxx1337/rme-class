//! Visual review harness for reusable volume / fader controls.

use std::time::Duration;

use gpui_kit::component::label::Label;
use gpui_kit::component::radio::RadioGroup;
use gpui_kit::component::{ActiveTheme, Theme, ThemeMode};
use gpui_kit::*;
use rme_mixer_ui::{VolumePair, VolumePairEvent, VolumeScale};

struct UiTest {
    mix_stereo: Entity<VolumePair>,
    mix_mono: Entity<VolumePair>,
    output: Entity<VolumePair>,
    status: SharedString,
    tick: f32,
    _subscriptions: Vec<Subscription>,
    _meter_task: Task<()>,
}

impl UiTest {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mix_stereo = cx.new(|cx| {
            VolumePair::new(
                "analog-56",
                "Analog 5",
                "Analog 6",
                rme_mixer_ui::StereoVolume::new(VolumeScale::mixer(), true, 0.0, 0.0),
                window,
                cx,
            )
        });
        let mix_mono = cx.new(|cx| {
            VolumePair::new(
                "analog-78",
                "Analog 7",
                "Analog 8",
                rme_mixer_ui::StereoVolume::new(VolumeScale::mixer(), false, -6.0, -12.0),
                window,
                cx,
            )
        });
        let output = cx.new(|cx| {
            VolumePair::new(
                "phones-78",
                "Phones 7",
                "Phones 8",
                rme_mixer_ui::StereoVolume::new(
                    VolumeScale::mixer(),
                    true,
                    f32::NEG_INFINITY,
                    f32::NEG_INFINITY,
                ),
                window,
                cx,
            )
        });

        let subscriptions = [&mix_stereo, &mix_mono, &output]
            .into_iter()
            .map(|pair| {
                cx.subscribe(pair, |this, _, event: &VolumePairEvent, cx| {
                    match event {
                        VolumePairEvent::Changed(volume) => {
                            this.status = if volume.stereo {
                                format!("stereo  {}", volume.scale.format(volume.left_db())).into()
                            } else {
                                format!(
                                    "mono  {}   {}",
                                    volume.scale.format(volume.left_db()),
                                    volume.scale.format(volume.right_db())
                                )
                                .into()
                            };
                        }
                        VolumePairEvent::Balance(value) => {
                            this.status =
                                format!("balance  {}", rme_mixer_ui::format_balance(*value)).into();
                        }
                    }
                    cx.notify();
                })
            })
            .collect();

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

        Self {
            mix_stereo,
            mix_mono,
            output,
            status: "Drag a fader or type in the box. Stereo shows the pair name; turn Stereo off to split into the two channel names.".into(),
            tick: 0.0,
            _subscriptions: subscriptions,
            _meter_task: meter_task,
        }
    }

    fn push_fake_meters(&mut self, cx: &mut Context<Self>) {
        let t = self.tick;
        self.mix_stereo.update(cx, |pair, cx| {
            pair.set_peaks(bounce(-12.0, t, 0.0), bounce(-18.0, t, 1.1), cx);
        });
        self.mix_mono.update(cx, |pair, cx| {
            pair.set_peaks(bounce(-8.0, t, 0.4), bounce(1.5, t, 2.0), cx);
        });
        self.output.update(cx, |pair, cx| {
            pair.set_peaks(f32::NEG_INFINITY, bounce(-24.0, t, 0.7), cx);
        });
        cx.notify();
    }
}

fn bounce(base: f32, t: f32, phase: f32) -> f32 {
    (base + 5.0 * (t + phase).sin()).clamp(-64.5, 6.0)
}

impl Render for UiTest {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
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
            .child(Label::new("ui-test — volume controls"))
            .child(
                Label::new(format!(
                    "Range {:+.1} … {:+.1} dB, step {:.1} dB, floor −{:.0} dB reads as -inf. Analog 5 and Analog 6 join as Analog 5/6.",
                    scale.min_db, scale.max_db, scale.step_db, -scale.neg_inf_db
                ))
                .text_color(theme.muted_foreground),
            )
            .child(
                div()
                    .flex()
                    .gap_4()
                    .items_start()
                    .child(self.mix_stereo.clone())
                    .child(self.mix_mono.clone())
                    .child(self.output.clone()),
            )
            .child(
                Label::new(self.status.clone()).text_color(theme.muted_foreground),
            )
    }
}

fn main() {
    application().with_assets(assets::Assets).run(|cx| {
        init(cx);

        let bounds = Bounds::centered(None, size(px(1180.), px(680.)), cx);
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

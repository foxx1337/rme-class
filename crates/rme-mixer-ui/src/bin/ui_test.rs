//! Visual review harness for reusable volume / fader controls.

use gpui_kit::component::label::Label;
use gpui_kit::component::ActiveTheme;
use gpui_kit::*;
use rme_mixer_ui::{VolumePair, VolumePairEvent, VolumeScale};

struct UiTest {
    mix_stereo: Entity<VolumePair>,
    mix_mono: Entity<VolumePair>,
    output: Entity<VolumePair>,
    status: SharedString,
    _subscriptions: Vec<Subscription>,
}

impl UiTest {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mix_stereo = cx.new(|cx| {
            VolumePair::new(
                "mix-stereo",
                "Mix send 1/2",
                rme_mixer_ui::StereoVolume::new(VolumeScale::mixer(), true, 0.0, 0.0),
                window,
                cx,
            )
        });
        let mix_mono = cx.new(|cx| {
            VolumePair::new(
                "mix-mono",
                "Mix send 3/4",
                rme_mixer_ui::StereoVolume::new(VolumeScale::mixer(), false, -6.0, -12.0),
                window,
                cx,
            )
        });
        let output = cx.new(|cx| {
            VolumePair::new(
                "output",
                "Output 1/2",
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
                    let VolumePairEvent::Changed(volume) = event;
                    this.status = if volume.stereo {
                        format!("stereo  {}", volume.scale.format(volume.left_db())).into()
                    } else {
                        format!(
                            "mono  L {}   R {}",
                            volume.scale.format(volume.left_db()),
                            volume.scale.format(volume.right_db())
                        )
                        .into()
                    };
                    cx.notify();
                })
            })
            .collect();

        Self {
            mix_stereo,
            mix_mono,
            output,
            status: "Drag a fader or type in the box. Stereo keeps L/R together; turn Stereo off to split.".into(),
            _subscriptions: subscriptions,
        }
    }
}

impl Render for UiTest {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let scale = VolumeScale::mixer();

        div()
            .flex()
            .flex_col()
            .size_full()
            .gap_4()
            .p_4()
            .bg(theme.background)
            .text_color(theme.foreground)
            .child(Label::new("ui-test — volume controls"))
            .child(
                Label::new(format!(
                    "Range {:+.1} … {:+.1} dB, step {:.1} dB, floor −{:.0} dB reads as -inf. Linking copies left onto right.",
                    scale.min_db, scale.max_db, scale.step_db, -scale.neg_inf_db
                ))
                .text_color(theme.muted_foreground),
            )
            .child(
                div()
                    .flex()
                    .gap_4()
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

        let bounds = Bounds::centered(None, size(px(920.), px(520.)), cx);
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

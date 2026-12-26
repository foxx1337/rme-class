//! Wired Fireface UCX II mixer window.

use gpui_kit::*;
use rme_mixer_ui::mixer::MixerApp;

fn main() {
    application().with_assets(assets::Assets).run(|cx| {
        init(cx);
        let bounds = Bounds::centered(None, size(px(1600.), px(980.)), cx);
        open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("rme-mixer".into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            cx,
            |window, cx| cx.new(|cx| MixerApp::new(window, cx)),
        )
        .detach_and_log_err(cx);
    });
}

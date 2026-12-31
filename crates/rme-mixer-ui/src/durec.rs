//! DURec transport and status for the right-hand mixer panel.

use gpui_kit::component::button::Button;
use gpui_kit::component::label::Label;
use gpui_kit::component::select::{SearchableVec, Select, SelectEvent, SelectState};
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState};
use gpui_kit::component::{ActiveTheme, Disableable as _, IndexPath, Sizable as _};
use gpui_kit::*;
use rme_ucxii::{DurecCommand, DurecState};

const DROPDOWN_WIDTH: Pixels = px(148.);

#[derive(Clone, Debug)]
pub enum DurecEvent {
    Command(DurecCommand),
}

/// DURec controls shown under Control Room.
pub struct DurecPanel {
    live: DurecState,
    file: Entity<SelectState<SearchableVec<String>>>,
    file_labels: Vec<String>,
    time: Entity<SliderState>,
    applying: bool,
    locked: bool,
    ui_scale: f32,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<DurecEvent> for DurecPanel {}

impl DurecPanel {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let file = cx
            .new(|cx| SelectState::new(SearchableVec::new(Vec::<String>::new()), None, window, cx));
        let time = cx.new(|_| SliderState::new().min(0.0).max(1.0).step(1.0));
        let subscriptions = vec![
            cx.subscribe(&file, |this, _, event, cx| {
                if this.applying || this.locked {
                    return;
                }
                let SelectEvent::Confirm(value) = event;
                let Some(label) = value else {
                    return;
                };
                let Some(index) = this.file_labels.iter().position(|item| item == label) else {
                    return;
                };
                cx.emit(DurecEvent::Command(DurecCommand::Select(index as u16)));
            }),
            cx.subscribe_in(&time, window, |this, _, event, window, cx| {
                if this.applying || this.locked {
                    return;
                }
                if let SliderEvent::Release(value) = event {
                    let seconds = match value {
                        gpui_kit::component::slider::SliderValue::Single(value) => *value,
                        gpui_kit::component::slider::SliderValue::Range(start, _) => *start,
                    }
                    .round()
                    .clamp(0.0, u16::MAX as f32) as u16;
                    this.live.time = seconds as i16;
                    cx.emit(DurecEvent::Command(DurecCommand::Seek(seconds)));
                    this.sync_time(window, cx);
                    cx.notify();
                }
            }),
        ];
        Self {
            live: DurecState::default(),
            file,
            file_labels: Vec::new(),
            time,
            applying: false,
            locked: false,
            ui_scale: 1.0,
            _subscriptions: subscriptions,
        }
    }

    pub fn set_ui_scale(&mut self, scale: f32, cx: &mut Context<Self>) {
        if (self.ui_scale - scale).abs() > f32::EPSILON {
            self.ui_scale = scale;
            cx.notify();
        }
    }

    pub fn set_locked(&mut self, locked: bool, cx: &mut Context<Self>) {
        if self.locked != locked {
            self.locked = locked;
            cx.notify();
        }
    }

    pub fn apply(&mut self, live: DurecState, window: &mut Window, cx: &mut Context<Self>) {
        self.live = live;
        let labels = file_labels(&self.live);
        let selected = selected_index(&self.live);
        self.applying = true;
        if labels != self.file_labels {
            self.file_labels = labels.clone();
            self.file.update(cx, |select, cx| {
                select.set_items(SearchableVec::new(labels), window, cx);
            });
        }
        self.file.update(cx, |select, cx| {
            select.set_selected_index(selected.map(IndexPath::new), window, cx);
        });
        self.sync_time(window, cx);
        self.applying = false;
        cx.notify();
    }

    pub fn body(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let muted = cx.theme().muted_foreground;
        let locked = self.locked;
        let sample = selected_file(&self.live)
            .map(|file| {
                if file.samplerate == 0 {
                    "—".to_string()
                } else {
                    format!("{} Hz", file.samplerate)
                }
            })
            .unwrap_or_else(|| "—".to_string());
        let channels = selected_file(&self.live)
            .map(|file| file.channels.to_string())
            .unwrap_or_else(|| "—".to_string());
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(labeled_select(
                "File",
                Select::new(&self.file)
                    .small()
                    .disabled(locked)
                    .menu_width(DROPDOWN_WIDTH),
            ))
            .child(readout("Sample Rate", sample, muted))
            .child(readout("Channels", channels, muted))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(Label::new("Time"))
                    .child(Label::new(format_durec_time(self.live.time)).text_color(muted))
                    .child(Slider::new(&self.time).disabled(locked)),
            )
            .child(
                div()
                    .flex()
                    .gap_1()
                    .child(transport(
                        "durec-stop",
                        "Stop",
                        DurecCommand::Stop,
                        locked,
                        cx,
                    ))
                    .child(transport(
                        "durec-play",
                        "Play",
                        DurecCommand::Play,
                        locked,
                        cx,
                    ))
                    .child(transport(
                        "durec-record",
                        "Record",
                        DurecCommand::Record,
                        locked,
                        cx,
                    ))
                    .child(
                        Button::new("durec-delete")
                            .small()
                            .label("Delete")
                            .disabled(locked || selected_index(&self.live).is_none())
                            .on_click(cx.listener(|this, _, _, cx| {
                                if this.locked {
                                    return;
                                }
                                let Some(index) = selected_index(&this.live) else {
                                    return;
                                };
                                cx.emit(DurecEvent::Command(DurecCommand::Delete(index as u16)));
                            })),
                    ),
            )
            .child(readout("Status", status_label(self.live.status), muted))
            .child(readout(
                "Position",
                format!("{}%", self.live.position),
                muted,
            ))
            .child(readout(
                "USB Load",
                format!("{}%", self.live.usb_load),
                muted,
            ))
            .child(readout(
                "USB Errors",
                self.live.usb_errors.to_string(),
                muted,
            ))
            .child(readout(
                "Free",
                format!("{:.1} GB", self.live.free_space_gb),
                muted,
            ))
            .child(readout(
                "Total",
                format!("{:.1} GB", self.live.total_space_gb),
                muted,
            ))
            .child(readout(
                "Record Time",
                format_durec_time(self.live.record_time as i16),
                muted,
            ))
    }

    fn sync_time(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let max = selected_file(&self.live)
            .map(|file| f32::from(file.length).max(1.0))
            .unwrap_or(1.0);
        let value = f32::from(self.live.time.max(0)).min(max);
        self.time.update(cx, |slider, cx| {
            slider.set_max(max, window, cx);
            slider.set_value(value, window, cx);
        });
    }
}

fn transport(
    id: &'static str,
    label: &'static str,
    cmd: DurecCommand,
    locked: bool,
    cx: &mut Context<DurecPanel>,
) -> impl IntoElement {
    Button::new(id)
        .small()
        .label(label)
        .disabled(locked)
        .on_click(cx.listener(move |this, _, _, cx| {
            if this.locked {
                return;
            }
            cx.emit(DurecEvent::Command(cmd));
        }))
}

fn labeled_select(label: &'static str, select: impl IntoElement) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(Label::new(label))
        .child(select)
}

fn readout(label: &'static str, value: String, muted: Hsla) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap_2()
        .child(Label::new(label))
        .child(Label::new(value).text_color(muted))
}

fn file_labels(live: &DurecState) -> Vec<String> {
    live.files
        .iter()
        .enumerate()
        .map(|(index, file)| {
            if file.name.is_empty() {
                format!("File {}", index + 1)
            } else {
                file.name.clone()
            }
        })
        .collect()
}

fn selected_index(live: &DurecState) -> Option<usize> {
    let index = usize::try_from(live.file).ok()?;
    (index < live.files.len()).then_some(index)
}

fn selected_file(live: &DurecState) -> Option<&rme_ucxii::DurecFile> {
    selected_index(live).and_then(|index| live.files.get(index))
}

pub fn status_label(status: i16) -> String {
    match status {
        0 => "No Media",
        1 => "Filesystem Error",
        2 => "Initializing",
        3 => "Reinitializing",
        5 => "Stopped",
        6 => "Recording",
        10 => "Playing",
        11 => "Paused",
        other => return format!("Status {other}"),
    }
    .to_string()
}

pub fn format_durec_time(seconds: i16) -> String {
    let seconds = i32::from(seconds.max(0));
    format!(
        "{:02}:{:02}:{:02}",
        seconds / 3600,
        (seconds / 60) % 60,
        seconds % 60
    )
}

#[cfg(test)]
mod tests {
    use super::{format_durec_time, status_label};

    #[test]
    fn durec_status_and_time_match_oscmix() {
        assert_eq!(status_label(0), "No Media");
        assert_eq!(status_label(5), "Stopped");
        assert_eq!(status_label(6), "Recording");
        assert_eq!(status_label(10), "Playing");
        assert_eq!(format_durec_time(3661), "01:01:01");
    }
}

//! Right-hand MIDI, clock, hardware, reverb, echo, and control room panel.

use gpui_kit::component::accordion::Accordion;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::label::Label;
use gpui_kit::component::scroll::{Scrollbar, ScrollbarMode};
use gpui_kit::component::select::{SearchableVec, Select, SelectEvent, SelectState};
use gpui_kit::component::{ActiveTheme, Disableable as _, IndexPath, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rme_ucxii::{DeviceId, DurecCommand, DurecState};

use crate::bind::{ClockHardwareLive, ControlRoomLive, ReverbEchoLive};
use crate::config::RightPanelSections;
use crate::control_room::{ControlRoomEvent, ControlRoomPanel};
use crate::durec::{DurecEvent, DurecPanel};
use crate::fx::{ReverbEchoEvent, ReverbEchoPanel};
use crate::host::midi_port_label;
use crate::scale::scaled_px;

/// Fits the longest hardware label plus the chevron.
pub(crate) const PANEL_WIDTH: Pixels = px(260.);
/// Overlay track width used by gpui-kit's vertical scrollbar.
pub(crate) const SCROLLBAR_GUTTER: Pixels = px(16.);
const DROPDOWN_WIDTH: Pixels = px(148.);

pub const CLOCK_SOURCE_LABELS: &[&str] = &["Internal", "Word Clock", "S/PDIF", "AES", "Optical"];
pub const OPTICAL_OUT_LABELS: &[&str] = &["ADAT", "S/PDIF"];
pub const SPDIF_OUT_LABELS: &[&str] = &["Consumer", "Professional"];
pub const CC_MIX_LABELS: &[&str] = &["TotalMix", "6 ch. + phones", "8 ch.", "20 ch."];
pub const STANDALONE_ARC_LABELS: &[&str] = &["Volume", "1s op", "Normal"];
pub const LOCK_KEYS_LABELS: &[&str] = &["Off", "Keys", "All"];

#[derive(Clone, Debug)]
pub enum GlobalsPanelEvent {
    Midi(String),
    Edited,
    Durec(DurecCommand),
    Sections(RightPanelSections),
}

pub struct GlobalsPanel {
    midi: Entity<SelectState<SearchableVec<String>>>,
    clock_source: Entity<SelectState<SearchableVec<&'static str>>>,
    optical_out: Entity<SelectState<SearchableVec<&'static str>>>,
    spdif_out: Entity<SelectState<SearchableVec<&'static str>>>,
    cc_mix: Entity<SelectState<SearchableVec<&'static str>>>,
    standalone_arc: Entity<SelectState<SearchableVec<&'static str>>>,
    lock_keys: Entity<SelectState<SearchableVec<&'static str>>>,
    fx: Entity<ReverbEchoPanel>,
    control_room: Entity<ControlRoomPanel>,
    durec: Entity<DurecPanel>,
    midi_labels: Vec<String>,
    devices: Vec<DeviceId>,
    live: ClockHardwareLive,
    open: RightPanelSections,
    applying: bool,
    locked: bool,
    ui_scale: f32,
    scroll: ScrollHandle,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<GlobalsPanelEvent> for GlobalsPanel {}

impl GlobalsPanel {
    pub fn new(open: RightPanelSections, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let midi = select_strings(Vec::new(), None, window, cx);
        let clock_source = select_static(CLOCK_SOURCE_LABELS, 0, window, cx);
        let optical_out = select_static(OPTICAL_OUT_LABELS, 0, window, cx);
        let spdif_out = select_static(SPDIF_OUT_LABELS, 0, window, cx);
        let cc_mix = select_static(CC_MIX_LABELS, 0, window, cx);
        let standalone_arc = select_static(STANDALONE_ARC_LABELS, 0, window, cx);
        let lock_keys = select_static(LOCK_KEYS_LABELS, 0, window, cx);
        let fx = cx.new(|cx| ReverbEchoPanel::new(window, cx));
        let control_room = cx.new(|cx| ControlRoomPanel::new(window, cx));
        let durec = cx.new(|cx| DurecPanel::new(window, cx));

        let mut subscriptions = Vec::new();
        subscriptions.push(cx.subscribe(&fx, |_, _, event, cx| {
            let ReverbEchoEvent::Edited = event;
            cx.emit(GlobalsPanelEvent::Edited);
        }));
        subscriptions.push(cx.subscribe(&control_room, |_, _, event, cx| {
            let ControlRoomEvent::Edited = event;
            cx.emit(GlobalsPanelEvent::Edited);
        }));
        subscriptions.push(cx.subscribe(&durec, |_, _, event, cx| {
            let DurecEvent::Command(cmd) = event;
            cx.emit(GlobalsPanelEvent::Durec(*cmd));
        }));
        subscriptions.push(cx.subscribe(&midi, |this, _, event, cx| {
            if this.applying {
                return;
            }
            let SelectEvent::Confirm(value) = event;
            if let Some(label) = value {
                cx.emit(GlobalsPanelEvent::Midi(label.clone()));
            }
        }));
        subscriptions.push(subscribe_enum(
            cx,
            &clock_source,
            CLOCK_SOURCE_LABELS,
            |live, index| {
                live.clock_source = index;
            },
        ));
        subscriptions.push(subscribe_enum(
            cx,
            &optical_out,
            OPTICAL_OUT_LABELS,
            |live, index| {
                live.optical_out = index;
            },
        ));
        subscriptions.push(subscribe_enum(
            cx,
            &spdif_out,
            SPDIF_OUT_LABELS,
            |live, index| {
                live.spdif_out = index;
            },
        ));
        subscriptions.push(subscribe_enum(cx, &cc_mix, CC_MIX_LABELS, |live, index| {
            live.cc_mix = index;
        }));
        subscriptions.push(subscribe_enum(
            cx,
            &standalone_arc,
            STANDALONE_ARC_LABELS,
            |live, index| {
                live.standalone_arc = index;
            },
        ));
        subscriptions.push(subscribe_enum(
            cx,
            &lock_keys,
            LOCK_KEYS_LABELS,
            |live, index| {
                live.lock_keys = index;
            },
        ));

        Self {
            midi,
            clock_source,
            optical_out,
            spdif_out,
            cc_mix,
            standalone_arc,
            lock_keys,
            fx,
            control_room,
            durec,
            midi_labels: Vec::new(),
            devices: Vec::new(),
            live: ClockHardwareLive::default(),
            open,
            applying: false,
            locked: false,
            ui_scale: 1.0,
            scroll: ScrollHandle::new(),
            _subscriptions: subscriptions,
        }
    }

    pub fn set_locked(&mut self, locked: bool, cx: &mut Context<Self>) {
        if self.locked != locked {
            self.locked = locked;
            self.durec
                .update(cx, |panel, cx| panel.set_locked(locked, cx));
            cx.notify();
        }
    }

    pub fn set_ui_scale(&mut self, scale: f32, cx: &mut Context<Self>) {
        if (self.ui_scale - scale).abs() > f32::EPSILON {
            self.ui_scale = scale;
            self.fx
                .update(cx, |panel, cx| panel.set_ui_scale(scale, cx));
            self.control_room
                .update(cx, |panel, cx| panel.set_ui_scale(scale, cx));
            self.durec
                .update(cx, |panel, cx| panel.set_ui_scale(scale, cx));
            cx.notify();
        }
    }

    pub fn live(&self) -> ClockHardwareLive {
        self.live.clone()
    }

    pub fn fx_live(&self, cx: &App) -> ReverbEchoLive {
        self.fx.read(cx).live()
    }

    pub fn fx_slider_dragging(&self, cx: &App) -> bool {
        self.fx.read(cx).slider_dragging()
    }

    pub fn keep_dragged_fx(&self, live: &mut ReverbEchoLive, cx: &App) {
        let current = self.fx.read(cx).live();
        self.fx.read(cx).keep_dragged(live, &current);
    }

    pub fn control_room_live(&self, cx: &App) -> ControlRoomLive {
        self.control_room.read(cx).live()
    }

    pub fn control_room_slider_dragging(&self, cx: &App) -> bool {
        self.control_room.read(cx).slider_dragging()
    }

    pub fn keep_dragged_control_room(&self, live: &mut ControlRoomLive, cx: &App) {
        let current = self.control_room.read(cx).live();
        self.control_room.read(cx).keep_dragged(live, &current);
    }

    pub fn main_out_labels(&self, cx: &App) -> Vec<String> {
        self.control_room.read(cx).main_out_labels()
    }

    pub fn set_main_out_labels(
        &mut self,
        labels: Vec<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.main_out_labels(cx) == labels {
            return;
        }
        self.control_room.update(cx, |panel, cx| {
            panel.set_main_out_labels(labels, window, cx);
        });
    }

    pub fn set_devices(
        &mut self,
        devices: Vec<DeviceId>,
        selected: Option<&DeviceId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let labels: Vec<String> = devices.iter().map(midi_port_label).collect();
        let selected_index = selected.and_then(|want| {
            devices
                .iter()
                .position(|id| id.hw_name == want.hw_name || same_identity(id, want))
        });
        self.devices = devices;
        if labels != self.midi_labels {
            self.midi_labels = labels.clone();
            self.applying = true;
            self.midi.update(cx, |select, cx| {
                select.set_items(SearchableVec::new(labels), window, cx);
                select.set_selected_index(selected_index.map(IndexPath::new), window, cx);
            });
            self.applying = false;
        } else {
            self.applying = true;
            self.midi.update(cx, |select, cx| {
                select.set_selected_index(selected_index.map(IndexPath::new), window, cx);
            });
            self.applying = false;
        }
        cx.notify();
    }

    pub fn device_for_label(&self, label: &str) -> Option<DeviceId> {
        self.midi_labels
            .iter()
            .position(|item| item == label)
            .and_then(|index| self.devices.get(index).cloned())
    }

    pub fn apply_live(
        &mut self,
        live: &ClockHardwareLive,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.live = live.clone();
        self.applying = true;
        set_enum(&self.clock_source, live.clock_source, window, cx);
        set_enum(&self.optical_out, live.optical_out, window, cx);
        set_enum(&self.spdif_out, live.spdif_out, window, cx);
        set_enum(&self.cc_mix, live.cc_mix, window, cx);
        set_enum(&self.standalone_arc, live.standalone_arc, window, cx);
        set_enum(&self.lock_keys, live.lock_keys, window, cx);
        self.applying = false;
        cx.notify();
    }

    pub fn apply_fx(&mut self, live: &ReverbEchoLive, window: &mut Window, cx: &mut Context<Self>) {
        self.fx.update(cx, |panel, cx| {
            panel.apply_live(live, window, cx);
        });
    }

    pub fn apply_control_room(
        &mut self,
        live: &ControlRoomLive,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.control_room.update(cx, |panel, cx| {
            panel.apply_live(live, window, cx);
        });
    }

    pub fn apply_durec(&mut self, live: DurecState, window: &mut Window, cx: &mut Context<Self>) {
        self.durec.update(cx, |panel, cx| {
            panel.apply(live, window, cx);
        });
    }

    fn toggle(&mut self, field: BoolField, on: bool, cx: &mut Context<Self>) {
        if self.applying {
            return;
        }
        match field {
            BoolField::WckOut => self.live.wck_out = on,
            BoolField::WckSingle => self.live.wck_single = on,
            BoolField::WckTerm => self.live.wck_term = on,
            BoolField::StandaloneMidi => self.live.standalone_midi = on,
            BoolField::RemapKeys => self.live.remap_keys = on,
        }
        cx.emit(GlobalsPanelEvent::Edited);
        cx.notify();
    }
}

#[derive(Clone, Copy)]
enum BoolField {
    WckOut,
    WckSingle,
    WckTerm,
    StandaloneMidi,
    RemapKeys,
}

impl Render for GlobalsPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let scale = self.ui_scale;
        let muted = theme.muted_foreground;
        let border = theme.border;
        let sample = if self.live.sample_rate == 0 {
            "—".to_string()
        } else {
            format!("{} Hz", self.live.sample_rate)
        };
        let cc_mode = if self.live.cc_mode { "On" } else { "Off" };
        let scroll = self.scroll.clone();
        let gutter = scaled_px(SCROLLBAR_GUTTER, scale);
        let open = self.open;
        let locked = self.locked;
        let reverb = self
            .fx
            .update(cx, |panel, cx| panel.reverb_body(cx).into_any_element());
        let echo = self
            .fx
            .update(cx, |panel, cx| panel.echo_body(cx).into_any_element());
        let control_room = self
            .control_room
            .update(cx, |panel, cx| panel.body(cx).into_any_element());
        let durec = self
            .durec
            .update(cx, |panel, cx| panel.body(cx).into_any_element());
        div()
            .id("globals-panel-frame")
            .relative()
            .flex()
            .flex_col()
            .w(scaled_px(PANEL_WIDTH, scale) + gutter)
            .h_full()
            .flex_none()
            .overflow_hidden()
            .child(
                div()
                    .id("globals-panel")
                    .flex()
                    .flex_col()
                    .gap_3()
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(&scroll)
                    .p_2()
                    .pr(gutter)
                    .border_1()
                    .border_color(border)
                    .rounded_md()
                    .child(
                        Accordion::new("globals-sections")
                            .multiple(true)
                            .bordered(false)
                            .small()
                            .h_auto()
                            .item(|item| {
                                item.title(section_title("MIDI", muted))
                                    .open(open.midi)
                                    .child(labeled_select(
                                        "Port",
                                        Select::new(&self.midi)
                                            .small()
                                            .disabled(self.locked)
                                            .menu_width(scaled_px(DROPDOWN_WIDTH, scale)),
                                        scale,
                                    ))
                            })
                            .item(|item| {
                                item.title(section_title("Clock", muted))
                                    .open(open.clock)
                                    .child(
                                        section_body()
                                            .child(labeled_select(
                                                "Source",
                                                Select::new(&self.clock_source)
                                                    .small()
                                                    .disabled(self.locked)
                                                    .menu_width(scaled_px(DROPDOWN_WIDTH, scale)),
                                                scale,
                                            ))
                                            .child(readout("Sample Rate", sample, muted))
                                            .child(flag(
                                                "wck-out",
                                                "W. Clock Out",
                                                self.live.wck_out,
                                                BoolField::WckOut,
                                                locked,
                                                cx,
                                            ))
                                            .child(flag(
                                                "wck-single",
                                                "W. Clock Single",
                                                self.live.wck_single,
                                                BoolField::WckSingle,
                                                locked,
                                                cx,
                                            ))
                                            .child(flag(
                                                "wck-term",
                                                "W. Clock Term.",
                                                self.live.wck_term,
                                                BoolField::WckTerm,
                                                locked,
                                                cx,
                                            )),
                                    )
                            })
                            .item(|item| {
                                item.title(section_title("Hardware", muted))
                                    .open(open.hardware)
                                    .child(
                                        section_body()
                                            .child(labeled_select(
                                                "Optical Out",
                                                Select::new(&self.optical_out)
                                                    .small()
                                                    .disabled(self.locked)
                                                    .menu_width(scaled_px(DROPDOWN_WIDTH, scale)),
                                                scale,
                                            ))
                                            .child(labeled_select(
                                                "SPDIF Out",
                                                Select::new(&self.spdif_out)
                                                    .small()
                                                    .disabled(self.locked)
                                                    .menu_width(scaled_px(DROPDOWN_WIDTH, scale)),
                                                scale,
                                            ))
                                            .child(readout("CC Mode", cc_mode.to_string(), muted))
                                            .child(labeled_select(
                                                "CC Mix",
                                                Select::new(&self.cc_mix)
                                                    .small()
                                                    .disabled(self.locked)
                                                    .menu_width(scaled_px(DROPDOWN_WIDTH, scale)),
                                                scale,
                                            ))
                                            .child(flag(
                                                "standalone-midi",
                                                "Standalone MIDI",
                                                self.live.standalone_midi,
                                                BoolField::StandaloneMidi,
                                                locked,
                                                cx,
                                            ))
                                            .child(labeled_select(
                                                "Standalone ARC",
                                                Select::new(&self.standalone_arc)
                                                    .small()
                                                    .disabled(self.locked)
                                                    .menu_width(scaled_px(DROPDOWN_WIDTH, scale)),
                                                scale,
                                            ))
                                            .child(labeled_select(
                                                "Lock Keys",
                                                Select::new(&self.lock_keys)
                                                    .small()
                                                    .disabled(self.locked)
                                                    .menu_width(scaled_px(DROPDOWN_WIDTH, scale)),
                                                scale,
                                            ))
                                            .child(flag(
                                                "remap-keys",
                                                "Remap Keys",
                                                self.live.remap_keys,
                                                BoolField::RemapKeys,
                                                locked,
                                                cx,
                                            )),
                                    )
                            })
                            .item(|item| {
                                item.title(section_title("Reverb", muted))
                                    .open(open.reverb)
                                    .child(reverb)
                            })
                            .item(|item| {
                                item.title(section_title("Echo", muted))
                                    .open(open.echo)
                                    .child(echo)
                            })
                            .item(|item| {
                                item.title(section_title("Control Room", muted))
                                    .open(open.control_room)
                                    .child(control_room)
                            })
                            .item(|item| {
                                item.title(section_title("DURec", muted))
                                    .open(open.durec)
                                    .child(durec)
                            })
                            .on_toggle_click(cx.listener(|this, open: &[usize], _, cx| {
                                this.open = RightPanelSections::from_open_indices(open);
                                cx.emit(GlobalsPanelEvent::Sections(this.open));
                                cx.notify();
                            })),
                    ),
            )
            .when(self.locked, |this| {
                this.child(
                    div()
                        .id("globals-startup-lock")
                        .absolute()
                        .inset_0()
                        .occlude(),
                )
            })
            .child(
                div()
                    .absolute()
                    .top_0()
                    .right_0()
                    .bottom_0()
                    .w(gutter)
                    .child(
                        Scrollbar::vertical(&scroll)
                            .id("globals-panel-scrollbar")
                            .mode(ScrollbarMode::Always)
                            .viewport_from_layout(),
                    ),
            )
    }
}

fn section_body() -> Div {
    div().flex().flex_col().gap_3()
}

fn section_title(title: &'static str, muted: Hsla) -> impl IntoElement {
    Label::new(title).text_color(muted)
}

fn labeled_select(label: &'static str, select: impl IntoElement, _scale: f32) -> impl IntoElement {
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

fn flag(
    id: &'static str,
    label: &'static str,
    checked: bool,
    field: BoolField,
    locked: bool,
    cx: &mut Context<GlobalsPanel>,
) -> impl IntoElement {
    Checkbox::new(id)
        .small()
        .label(label)
        .checked(checked)
        .disabled(locked)
        .on_change(cx.listener(move |this, on: &bool, _, cx| {
            if this.locked {
                return;
            }
            this.toggle(field, *on, cx);
        }))
}

fn select_static(
    labels: &'static [&'static str],
    index: usize,
    window: &mut Window,
    cx: &mut Context<GlobalsPanel>,
) -> Entity<SelectState<SearchableVec<&'static str>>> {
    cx.new(|cx| {
        SelectState::new(
            SearchableVec::new(labels.to_vec()),
            Some(IndexPath::new(index)),
            window,
            cx,
        )
    })
}

fn select_strings(
    labels: Vec<String>,
    index: Option<usize>,
    window: &mut Window,
    cx: &mut Context<GlobalsPanel>,
) -> Entity<SelectState<SearchableVec<String>>> {
    cx.new(|cx| {
        SelectState::new(
            SearchableVec::new(labels),
            index.map(IndexPath::new),
            window,
            cx,
        )
    })
}

fn subscribe_enum(
    cx: &mut Context<GlobalsPanel>,
    select: &Entity<SelectState<SearchableVec<&'static str>>>,
    labels: &'static [&'static str],
    assign: fn(&mut ClockHardwareLive, i16),
) -> Subscription {
    cx.subscribe(select, move |this, _, event, cx| {
        if this.applying {
            return;
        }
        let SelectEvent::Confirm(value) = event;
        if let Some(name) = value {
            if let Some(index) = labels.iter().position(|label| label == name) {
                assign(&mut this.live, index as i16);
                cx.emit(GlobalsPanelEvent::Edited);
                cx.notify();
            }
        }
    })
}

fn set_enum(
    select: &Entity<SelectState<SearchableVec<&'static str>>>,
    value: i16,
    window: &mut Window,
    cx: &mut Context<GlobalsPanel>,
) {
    let index = value.max(0) as usize;
    select.update(cx, |select, cx| {
        select.set_selected_index(Some(IndexPath::new(index)), window, cx);
    });
}

fn same_identity(a: &DeviceId, b: &DeviceId) -> bool {
    a.hw_name == b.hw_name
        || (a.serial.is_some() && a.serial == b.serial)
        || (a.serial.is_none() && b.serial.is_none() && a.name == b.name)
}

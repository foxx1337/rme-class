# Mixer UI controls

This note records the current behavior of the reusable gpui-kit controls in
`crates/rme-mixer-ui`. Review them with:

```
cargo run -p rme-mixer-ui --bin ui-test
```

`ui-test` feeds fake fader values and fake meter peaks. It does not talk to
the UCX II crate. The current review shows one channel-strip shell per UCX
II category on a single row, with the output strips after the playback
strip, and one global Submix control for the selected output.

The wired mixer window uses the same approved strips and pop-outs:

```
cargo run -p rme-class
cargo run -p rme-class -- --mixer
```

A right-hand panel holds MIDI, Clock, Hardware, Reverb, Echo, Control Room, and DURec.
Each of those sections is collapsible. The header keeps the muted section
title and adds a chevron. Closed, only the header row remains. Open, the
same controls appear under it. Several sections can stay open. All sections
start open. Open and closed state is saved in `ui.toml` as `right_panel`.
The MIDI dropdown
lists discovered Fireface UCX II ports. Choosing a port stores
`midi_serial`, `midi_name`, and `midi_hw_name` in `ui.toml` and opens
that port. Serial is the identity that survives a card-index change.
If `ui.toml` has no saved port, the mixer opens the first discovered
UCX II and then stores that identity. If the saved port is missing,
the chrome says so, the mixer stays usable, and no other UCX II is
opened in its place. Discovery lists ports without claiming the MIDI
node. Connection status stays on the title row. The mixer retries the
chosen port after disconnect. On disconnect the mixer drops that session.
While the card is gone it waits until discovery lists that same UCX II
again, then opens a new session, refreshes, and writes saved routing,
the same way process start does. At startup the window paints the
saved `ui.toml` values immediately and keeps every control disabled
until the card dump is complete, including the late Room EQ read at
`0x35D0`. The first paint does not wait on that register. If `0x35D0`
never arrives, the existing 5 s refresh timeout still unlocks the
controls and the saved Room EQ stays. Playback mix is not in the dump,
so those faders keep the saved levels.

Clock shows Source, a read-only Sample Rate, and W. Clock Out, Single,
and Term. Hardware shows Optical Out, SPDIF Out, read-only CC Mode,
CC Mix, Standalone MIDI, Standalone ARC, Lock Keys, and Remap Keys.
Those writable controls follow the card after refresh. Sample Rate and
CC Mode are labels. Loopback, EQ/Dyn record, and DSP load stay off this
panel.

Reverb and Echo sit under Hardware in the same right-hand panel. Reverb has Enabled, Type,
Pre Delay 0…999, Low Cut 20…500 Hz, Room Scale 0.50…3.00, Attack 5…400,
Hold 5…400, Release 5…400, High Cut 2000…20000 Hz, Time 0.1…4.9 s,
High Damp 2000…20000 Hz, Smooth 0…100, Volume −65.0…+6.0 dB, and Width
0.00…1.00. Type uses the 15 oscmix names, from Small Room through Space.
Room Scale stays enabled for types before Envelope. Attack is enabled
only for Envelope. Hold and Release are enabled for Envelope and Gated.
Time and High Damp are enabled only for Space. Echo has Enabled, Type
(Stereo Echo, Stereo Cross, Pong Echo), Delay 0.000…2.000 s, Feedback
0…100, High Cut (Off, 16 kHz, 12 kHz, 8 kHz, 4 kHz, 2 kHz), Volume
−65.0…+6.0 dB, and Width 0.00…1.00. Each slider has a numeric box
60 px wide so five characters such as `-65.0` and `20000` fit. Wheel
over the slider still updates the value and the box while the box has
focus. These controls follow the card after refresh.

Control Room sits under Echo in the same right-hand panel. It has Main Out,
Mono, Mute Enable, Dim Reduction −65.0…0.0 dB, Dim, and Recall −65.0…0.0 dB.
Main Out lists the ten stereo output pairs, then None. Pair labels use the
device output names, such as Analog 1/2 and Phones 7/8. Dim Reduction and
Recall each have a slider and a 60 px numeric box. Wheel over the slider
still updates the value and the box while the box has focus. These
controls follow the card after refresh.

DURec sits under Control Room in the same right-hand panel. It has File,
Sample Rate, Channels, Time, Stop, Play, Record, and Delete. Status, Position,
USB Load, USB Errors, Free, Total, and Record Time follow the card. Choosing a
file selects it. Moving Time seeks. The opening dump does not wait for DURec.
After the mixer is open, it requests DURec status while connected, including
while the window is hidden. The DURec section fills in when those registers
arrive. Record View is not on the strips.

Room EQ is output-only. Each output strip has an `R` button after
Settings, EQ, and D. The tooltip is `Room Equalizer`. Input and playback
strips have no `R` button. Clicking `R` opens a wider pop-out with the
Room EQ enable, `Load preset` and `Save preset` buttons on that same row,
a 9-band graph that stays visible, and the nine bands in columns.
`Load preset` opens a file browser and reads an AutoEq / Equalizer APO
`ParametricEQ.txt` or `FixedBandEQ.txt` file. Those files list filter
type, frequency, gain, and Q. A 10-band preset is fitted onto the card's
9 bands. `Save preset` opens a file browser and writes the current 9
bands in that same Filter-line format, with no Preamp line and no delay.
A saved file loads back through the same loader. Enable and delay stay
as they are. `GraphicEQ.txt`, CSV responses, and impulse WAVs are
rejected. The Room EQ graph uses the same 20 Hz…20 kHz axis and the same
`100` / `1k` / `10k` / `20k` labels as the 3-band EQ graph. Each band gain is a vertical slider. Freq and Q are input boxes
only. Band type on bands 1, 8, and 9 is a narrow dropdown: the closed
control shows `Pk`, `LS`, `HS`, `HP`, or `LP`, and the open menu and
tooltip keep the full name. Delay is 0.00…42.00 ms in steps of 0.01 ms.
The protocol wiki lists dump `0x35D0` as `int*100, 0.00ms-42.5ms`, so
one register count is 0.01 ms. The crate now uses scale `0.01`, and a
write of 6.06 ms stores raw `606`. oscmix still uses scale `0.001` with
max 425. The UCX II has 9 Room EQ bands on hardware
outputs. The crate maps all 20 outputs. The User's Guide says Room EQ is
output-only and that at most 16 channels or 8 stereo channels can run at
once. The mixer follows the crate map and does not enforce that cap.
Band 1 types are Peak, Low Shelf, High Pass, and Low Pass. Bands 8 and 9
are Peak, High Shelf, Low Pass, and High Pass. Bands 2…7 are Peak. Each
band has Gain −20.0…+20.0 dB, Freq 20…20000 Hz, and Q 0.4…9.9. The
pop-out is 700 px wide at scale 1. Value boxes are 60 px wide so five
digits such as `20000` and `-20.0` fit. Wheel over a slider still updates
the box while it has focus. Dump registers are read from `0x35D0`; writes go to `0x3400` and also to
`0x35D0`, because some firmware ignores the `0x3400` write. A local write
updates both registers. Until the card echo, or 500 ms, a disagreeing dump
of the read register does not restore the previous value. After refresh,
dump fields are the source of truth when the enable register is 0 or 1.
Any other enable dump value is ignored, and the `ui.toml` enable is kept.

Input and playback faders write mix sends to
the selected Submix. Mix writes update the local mix model immediately.
Output faders write output volume. Every control write, including
Dynamics, clock, hardware, reverb, echo, control room, Room EQ, buttons, dropdowns,
and checkboxes, updates the local snapshot before the card write, the same
way mix writes do. A later card echo may still confirm the value. Until
the card agrees, a stale read does not restore the previous value, and
the mixer keeps the value the user set. Clock, hardware, reverb, echo,
control room, and Room EQ keep that local hold for 500 ms, the same way
strip controls do.
While any slider is being dragged, a card snapshot does not overwrite
that slider. The card value is applied after
the drag ends. During a drag the mixer keeps only the latest value for
that control and sends that value, without waiting behind older drag
steps. Meter demand and `ui.toml` are
not updated on every pointer move. Typed values and the value at drag end
still reach the card. Channel meters run while the mixer window is visible. They pause when the
window is minimized or otherwise hidden, and resume on the next 80 ms meter
request after the window is visible again. Heartbeat, MIDI reads, disconnect
checks, and device listing keep running while the window is hidden.
Meter peaks update the strips without rebuilding every control from a full
card snapshot. A resize frame skips strip scale work when the fitted scale
did not change. The fitted strip scale is reused until the viewport, a
stereo flag, or an open pop-out changes. Settings, EQ, and Dynamics panels
are created when that pop-out opens, and they show the current values.
During a drag the strips keep resizing. Scale updates the strip once per
frame, and the faders and pop-out controls follow that same redraw.
Dynamics and Auto Level meters are requested only while a D pop-out is
open. The Submix dropdown is 140 px wide at scale 1. A Dark checkbox on the title row
switches the theme. UI-only choices persist in `$XDG_CONFIG_HOME/rme-mixer/ui.toml`, or
`~/.config/rme-mixer/ui.toml`. The `dark` key restores the theme on launch.
The chosen MIDI port is stored beside those keys. Right-hand section
open flags are stored as `right_panel`. Mix routing is stored
as `routing.input` and
`routing.playback`. Playback sends are saved because the card does not
report them. After a mix fader or balance edit, the mixer writes the
owned sends into `ui.toml`. On the next start, and again after reconnect,
after the session opens and the refresh dump settles, the application
sends that saved routing to the card. If `ui.toml` has no `routing`
table, the card mix is left as it is. Hardware-input mix can still be
read from the card dump.
The mixer computes one scale from the window size:
`min(width / 1600, height / 1320)`. Scale 1 keeps the default layout.
Pixel sizes are multiplied by that scale. Text follows the same scale
through the window rem size. The Input, Playback, and Output rows stay
left of the right-hand panel and resize with the window. Their width is
the window minus padding, the panel gap, and the panel plus its scrollbar
gutter. If a row, including split pairs or an open pop-out, is wider than
that space, the strips shrink further so they still fit. Strip text,
padding, and internal gaps follow that strip scale, the same way card
width does. Category labels and channel names stay on one line. Those rows do
not scroll horizontally. The right-hand MIDI, Clock, Hardware, Reverb, Echo,
Control Room, and DURec panel stays beside those rows. That panel scrolls vertically
and shows a vertical scroll bar. The default window is 1600×1320 so the title, Submix,
and three strip rows, including Output, fit without vertical scroll.
`ui-test` uses the same control scale against its 1480×760 design window.
Window position and size persist in `ui.toml` as `window_x`, `window_y`,
`window_width`, and `window_height`, and restore on launch. A saved size
still restores. Geometry is written after a move or resize settles.

## Fader range

`VolumeScale::mixer()` in `crates/rme-mixer-ui/src/db.rs` matches the UCX II
mix-send and output-volume scale:

| Limit | Value |
| --- | --- |
| Bottom / floor | −65.0 dB, stored and shown as `-inf` |
| Top | +6.0 dB |
| Step | 0.1 dB |
| Unity | 0.0 dB |

The track is linear in dB. `-inf` sits at the bottom. Values at or below
−65.0 dB collapse to `-inf`. Values above +6.0 dB clamp to +6.0 dB.

Dragging updates live through the whole travel, including +6.0 dB at the top
and `-inf` at the floor. Pointer motion continues if the drag leaves the
track, and positions past either end clamp to that end.

`VolumeFader` in `fader.rs` is the single vertical control: track, thumb, and
a numeric box. Default travel is 160 px. The numeric box is 44 px wide.
On the strip, the box sits just below the slider and is 60 px wide.
Settings Gain and FX Send / Return boxes sit under their sliders and are
60 px wide so values such as `-50.2` fit. Volume cal also sits under its
slider.

## Numeric box

The box and the fader stay linked.

- The box shows one decimal place, or `-inf` at the floor (`format_box`).
  Volume cal uses two decimal places because its step is 0.01 dB.
- Typing updates the fader on each change when the text parses.
- Enter or blur commits the value and rewrites the box from the stored dB.
- Accepted text: a number, an optional `dB` suffix, `-inf` / `-infinity`,
  or `+inf` / `infinity` (the last two become +6.0 dB). Empty or `-` is ignored.
- Parsed numbers snap to 0.1 dB and clamp to the scale.

While the box has focus, fader motion does not overwrite the typed text unless
the fader is being dragged. Dragging moves focus to the track so the box stays
in sync.

## Focus

The fader track is a tab stop. Pointer down on the track focuses it.

A focused track draws a ring from the theme `ring` token at 50% opacity, inset
inside the track hitbox. The thumb border also uses `ring` while focused.

The balance track is also a tab stop and uses the same `ring` token.

## Keyboard

Keyboard applies only while the control has focus, and only when no modifier
is held.

Fader (`VolumeFader`):

| Key | Action |
| --- | --- |
| Up / Right | +0.1 dB |
| Down / Left | −0.1 dB |
| Page Up | +1.0 dB |
| Page Down | −1.0 dB |
| Home | 0.0 dB |
| End | +6.0 dB |

Balance (`BalanceControl`):

| Key | Action |
| --- | --- |
| Left / Down | −1 |
| Right / Up | +1 |
| Home | center (0) |
| End | −100 if the current value is left of center, otherwise +100 |

## Wheel

Wheel works over the fader track and its numeric box. It does not snap.

| Gesture | Fader | Balance |
| --- | --- | --- |
| Wheel up | +0.1 dB | +1 (toward right) |
| Wheel down | −0.1 dB | −1 (toward left) |
| Shift + wheel up | +1.0 dB | +10 |
| Shift + wheel down | −1.0 dB | −10 |

On Linux, Shift+wheel often arrives as a horizontal scroll. Both controls use
the vertical delta when it is non-zero, otherwise the horizontal delta.

Balance wheel values clamp to −100…100. Wheel over the balance control also
focuses it.

## Double-click

- Double-clicking a fader sets 0.0 dB.
- Double-clicking the balance track sets center (0).

## Markers

Each vertical fader draws ticks at 0, −6, −12, and −40 dB. The ticks use the
theme `ring` token, the same color as the control focus indicator. EQ band
gain faders draw only the 0 dB tick. The Settings Gain slider draws no
ticks.

## Drag snap

Dragging a fader snaps to those marks when the pointer value is within the
mark’s range. Shift disables snap. The wheel never snaps. `-inf` does not snap.

The range grows linearly from 1 dB at 0 dB to 6 dB at −40 dB:

```
range(mark) = 1.0 + (|mark| / 40) * 5.0
```

| Mark | Snap range |
| --- | --- |
| 0 dB | 1.00 dB |
| −6 dB | 1.75 dB |
| −12 dB | 2.50 dB |
| −40 dB | 6.00 dB |

If more than one mark is in range, the closer mark wins.

## Stereo split and join

`VolumePair` holds one stereo pair or two mono levels. In the strip shell,
a joined pair is one stereo strip. Unlinking shows two independent mono
strips.

Stereo shows one linked fader. Moving it writes the same dB to both sides.

Turning Stereo off splits the pair:

1. Read the current balance.
2. Keep the louder side at the stereo level.
3. Attenuate the quieter side with linear gain `(100 - |balance|) / 100`.
4. Fully left (−100) sets the right side to `-inf`. Fully right (+100) sets
   the left side to `-inf`. Center leaves both sides equal.

The quieter-side dB is `stereo_db + 20 * log10(gain)`, then snapped to the
0.1 dB scale.

Turning Stereo on joins the pair:

1. Stereo level is the louder of the two mono levels.
2. Balance is the inverse of the split law, recovered from the level
   difference.
3. Equal levels, or both `-inf`, restore center.
4. One side at `-inf` restores full left or full right.

Example: Analog 7 at −6.0 dB and Analog 8 at −12.0 dB join to stereo −6.0 dB
with balance L50, because `10^(−6/20) ≈ 0.50`.

Mono input and playback strips are independent. They have no balance
control. Mono output strips keep a Pan control.

## Balance

`BalanceControl` is the horizontal −100…100 slider. Default is 0, step 1.
The readout is `Lnn`, `C`, or `Rnn`. A center mark sits at 0. The
label and readout use a 12 px line, and the slider hit area is 12 px tall.
The track is 89 px wide, using the room inside the fixed strip width.

On input and playback strips the caption is `Balance`. It appears only
while the pair is stereo. Balance does not move the stereo fader. It is
applied when the pair is split, and restored when the pair is joined.

On output strips the same control is labeled `Pan`. It stays visible in
stereo and on each mono output strip. Output pan is local review state
and does not drive the stereo split law.

## Channel names

Strip titles come from the two channel names passed into `VolumePair`. L and R
are not used as channel names.

- Stereo title: `stereo_pair_name(left, right)`.
- Split titles: the original left and right names.

Name rules:

- Shared prefix plus trailing numbers: `Analog 5` + `Analog 6` → `Analog 5/6`.
- Shared prefix plus ` L` / ` R`: `SPDIF L` + `SPDIF R` → `SPDIF`.
- Otherwise: `left/right`.

`ui-test` shows one strip per UCX II category: Mic/Line 1/2, Inst/Line 3/4,
Analog 5/6, SPDIF, Playback Analog 1/2, Output Analog 1/2, Phones 7/8, and
ADAT 1/2.

## Meters

`LevelMeter` is a vertical peak bar on the same −65…+6 dB span as the fader.
`-inf` draws empty. Height matches the fader travel (160 px).

Color zones use theme tokens:

| Peak | Token |
| --- | --- |
| Below −6 dB | `success` |
| −6 dB to 0 dB | `warning` |
| Above 0 dB | `danger` |

The meter track uses `muted`.

Layout:

- Stereo: a left/right `MeterPair` to the left of the linked fader.
- Mono: one meter to the left of each fader.

`ui-test` drives peaks with a slow sine bounce every 50 ms. Phones 7/8 keeps
the left peak at `-inf`.

## Themes

`ui-test` has a Light / Dark radio. The wired mixer has a Dark checkbox.
Both call `Theme::change` and paint from
`cx.theme()` tokens: `background`, `foreground`, `muted`, `muted_foreground`,
`border`, `primary`, `blue`, `ring`, `success`, `warning`, and `danger`.
The mixer stores the Dark choice in `ui.toml` as `dark` and restores it
on launch.

Strip cards use `background` and `border`. A selected strip uses `ring`.
Fader fill uses `blue`. Balance thumb uses `primary`.

## Channel strip shells

`ChannelStrip` in `strip.rs` is the review shell for one UCX II category.
It reuses `VolumePair` / `VolumeFader`, meters, and the horizontal
−100…100 slider.

A joined stereo pair is one strip:

- Category label and pair name
- Mute (`M`) and solo (`S`), with tooltips `Mute` and `Solo`
- Stereo checkbox, balance or output pan, meters, and the linked fader.
  Stereo and mono keep the same meter, fader, and button spacing.
- Output strips show `Pan` in that slider slot. Input and playback strips
  show `Balance` while stereo, and keep an empty slot of the same height
  when split.
- The volume numeric box just below the slider. The box is 60 px wide so
  values such as `-50.0` fit.
- Settings, EQ, and D stacked vertically just to the right of the slider.
  Output strips add `R` after D. The bottom of D, or of R on outputs,
  aligns with the bottom of the vertical volume slider.
  The buttons sit as far from the right margin as `M` sits from the left
  margin. Settings uses `⚙` with tooltip `Settings`. EQ and D keep
  tooltips `Equalizer` and `Dynamics`. R uses tooltip `Room Equalizer`.
  Playback has Settings only, and that button bottom aligns with the slider.
  EQ, D, and R each draw a green bottom border inside the button while that
  strip's enable checkbox is checked, including when the pop-out is closed.
  The button size stays the same when the border appears or disappears. EQ
  follows the EQ checkbox, D follows the Dynamics checkbox, and R follows
  the Room EQ checkbox. The border is absent while that checkbox is off.

Submix destination is one global application setting, with a single
control. The wired mixer dropdown is 140 px wide at scale 1. Strips do not show a
per-strip output label. Input and playback faders address that one
selected output. Output faders set output volume.

Turning Stereo off splits the pair into two independent mono strips. Each
mono strip keeps its own Stereo checkbox, mute, solo, fader, and Settings /
EQ / D panels. Turning Stereo on from either mono strip joins the pair
again. Only the joined stereo strip shares those panels.

Clicking a strip selects it. Only the clicked strip keeps the selection
ring. The mixer clears selected on every other strip. Mute dims the strip.
Solo is UI-only.

Settings, EQ, D, and R are exclusive on that strip. Opening one closes the
others on the same strip. Clicking the active button closes the enclosed
panel. The panel sits immediately to the right of the strip. The EQ panel
matches GTK oscmix: EQ enable, plot, and bands 1/2/3 with type, gain,
frequency, and Q, plus Low Cut enable, slope, and frequency. The EQ
checkbox sits on the title line and uses `EQ` as its label. When that
checkbox is off, every other control in the panel is disabled. The panel
does not repeat the category name. The plot is 72 px tall, and the band and
Low Cut controls sit slightly below it. The plot clips the EQ curve to
the plot rectangle. The curve runs from about 20 Hz at the left edge to
about 20 kHz at the right edge. Labels under the plot are `100`, `1k`,
`10k`, and `20k`. `10k` sits at 10 kHz, and `20k` sits at the right edge.
Each band type button sits above
its gain slider. There is no Type label. Band gain reuses `VolumeFader`
on −20…+20 dB. The gain numeric boxes are 52 px wide so values such as
17.1 fit. Band 1 types are Peak, Low Shelf, High Pass, and Low
Pass. Band 2 is Peak. Band 3 types are Peak, High Shelf, Low Pass, and
High Pass. Frequency is 20…20000 Hz and Q is 0.4…9.9, both edited in
plain input boxes. Playback has no EQ or D buttons.

The D panel has two independent sections. Dynamics and Auto Level each
use the same small checkbox as 48V and EQ. Dynamics off disables Gain,
Attack, Release, Comp. T., Comp. Ratio, Exp. Thres., and Exp. Ratio.
Auto Level off disables Max Gain, Headroom, and Rise Time. Each checkbox
stays usable. Every Dynamics and Auto Level value is a label, horizontal
slider, and 52 px box. The box sits a little to the right of the slider.
Labels stay on one line. Comp. T. has the tooltip `Comp. Thres. dB`.

- Gain: −30.0…+30.0 dB, step 0.1
- Attack: 0…200, step 1
- Release: 100…999, step 1
- Comp. T.: −60.0…0.0 dB, step 0.1
- Comp. Ratio: 1.0…10.0, step 0.1
- Exp. Thres.: −99.0…+20.0 dB, step 0.1
- Exp. Ratio: 1.0…10.0, step 0.1
- Max Gain: 0.0…18.0 dB, step 0.1
- Headroom: 3.0…12.0 dB, step 0.1
- Rise Time: 0.1…9.9, step 0.1

dB fields show the unit in the label. Attack, Release, ratios, and Rise
Time show the number only. Values clamp to those ranges.

The Settings panel holds local fake state. It does not talk to the card.
Every strip uses one fixed size: 107 px wide and 360 px tall. Stereo and
mono cards share that width, including when Stereo is switched. Toggling
Stereo keeps the same spacing between meters, fader, and buttons.
Settings, EQ, and D stack just to the right of the slider, and the bottom
of D aligns with the bottom of the vertical volume slider. Those buttons
have the same distance to the right margin as `M` has to the left margin.
The strip ends at the volume-box row. The main fader and meter travel is
160 px. The strip volume box sits below the slider and is 60 px wide. The
Settings pop-out uses the same height, with 110 px faders so Gain, FX
Send / Return, and Volume cal fit. Gain, FX Send / Return, and Volume cal
boxes sit under their sliders. Gain and FX boxes are 60 px wide. Stereo,
balance, and output pan stay on the strip and are not repeated in Settings.
dB fields reuse `VolumeFader`:

- Input gain: Mic/Line 0…75 dB, Inst/Line and Analog 0…24 dB
- FX Send on inputs and playback, FX Return on outputs: mixer scale
- Volume cal on Analog and Phones outputs: −6.00…+6.00 dB, step 0.01.
  The box sits under the slider and is 52 px wide so values such as
  `-6.00` fit. The fader marks only 0 dB.
- Width on Input and Playback: −100…100, step 1, default 100. The control
  is a label, horizontal slider, and 52 px input box. Width is mix width of
  that stereo source into the selected Submix. It stays enabled only while
  the source pair and the selected Submix are both stereo, and is disabled
  when the source is split to mono or the Submix is mono.
- xfeed on Analog and Phones outputs: 0…5, step 1. The control is a
  label, horizontal slider, and 38 px input box. xfeed stays enabled on a
  joined stereo output and is disabled when the pair is split to mono.
- EQ band gain: −20…+20 dB

M/S Proc. and Phase R appear only while the strip is stereo. A mono strip
labels the phase checkbox `Phase`. A joined stereo strip keeps `Phase L`
and `Phase R`. Those checkboxes use the same small checkbox as 48V. 48V has
the tooltip `Phantom power`. Autoset has the tooltip `Automatically set
the input gain`. Reflevel is a dropdown. Input Inst/Line and Input Analog
offer +13 and +19. Output Analog offers +4, +13, and +19. Output Phones
offers Low and High.

| Category | Settings fields |
| --- | --- |
| Input Mic/Line | 48V, Gain, Autoset, FX Send, Width −100…100, M/S Proc., Phase L/R |
| Input Inst/Line | Instr. / hi-Z, Reflevel +13/+19, Gain, Autoset, FX Send, Width −100…100, M/S Proc., Phase L/R |
| Input Analog | Reflevel +13/+19, Gain, Autoset, FX Send, Width −100…100, M/S Proc., Phase L/R |
| Input digital | FX Send, Width −100…100, M/S Proc., Phase L/R |
| Playback | FX Send, Width −100…100, Phase L/R, M/S Proc. |
| Output Analog | Reflevel +4/+13/+19, FX Return, Phase L/R, xfeed 0…5, Volume cal |
| Output Phones | Reflevel Low/High, FX Return, Phase L/R, xfeed 0…5, Volume cal |
| Output digital | FX Return, Phase L/R |

Output Analog 1/2, Phones 7/8, and ADAT 1/2 sit on the same `ui-test` row
after Playback Analog 1/2. Each output strip has mute, the output-volume
fader, and Pan. Input and Playback Settings show Width while the source
pair is stereo. Analog and Phones Settings show the Reflevel dropdown,
xfeed, and Volume cal. Width is enabled only while the source pair and
the selected Submix are both stereo. xfeed is enabled only while the
output pair is stereo. Digital outputs have no Reflevel, xfeed, or
Volume cal.
Output strips have no submix combo.

Low Cut lives in the EQ panel on Input and Output. It has enable, then
one line with the label `Slope` next to a dropdown with 6/12/18/24 dB/o
and the label `Frequency` next to an input box for 20…500 Hz. Slope and
Frequency stay disabled while Low Cut is off. If the EQ checkbox is off,
Low Cut, Slope, and Frequency stay disabled.
Playback has no EQ or Low Cut.

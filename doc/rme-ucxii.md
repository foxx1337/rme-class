# Fireface UCX II crate and MIDI SysEx protocol

This note records the decisions in `crates/rme-ucxii` and the USB MIDI SysEx
traffic the crate exchanges with a Fireface UCX II in class-compliant mode.
Register maps and packet layout follow `/home/foxx/src/c/oscmix`
(`device_ffucxii.c`, `oscmix.c`, `sysex.c`, `main.c`, `tools/regtool.c`).
The crate does not speak OSC.

Hardware claims below are split by source:

- **Observed on this card** — live class-compliant dumps, a Windows
  driver-mode USB capture of the same unit, or a user listen/confirm in
  this Project session.
- **oscmix / protocol wiki** — `/home/foxx/src/c/oscmix` and
  [oscmix Protocol](https://github.com/michaelforney/oscmix/wiki/Protocol),
  which is an unofficial TotalMix USB capture write-up.
- **RME manual** — Fireface UCX II User's Guide.
- **Unconfirmed** — still open after those sources.

Review the live mixer with:

```
cargo run -p rme-class
cargo run -p rme-class -- --mixer
```

List matching MIDI ports with:

```
cargo run -p rme-class -- --list
```

Dump a typed snapshot with:

```
cargo run -p rme-class -- --dump
```

Default `rme-class` opens the mixer. `--list` lists matching MIDI ports.
`--dump` opens the first UCX II, waits for the refresh dump to settle, and
prints the typed snapshot.

## Crate decisions

- Linux only. The crate opens the class-compliant MIDI port itself. It does
  not spawn `oscmix`, `alsarawio`, or `alsaseqio`.
- Transport is ALSA raw MIDI, subdevice 1, name `Fireface UCX II` optionally
  followed by ` (serial)`. Discovery currently lists both capture and playback
  directions for that subdevice, so the same `hw:X,Y,1` line can appear twice.
- `MidiTransport` keeps a fake device for tests. `cargo test` does not need a
  sound card. Hardware tests run only when `RME_UCXII_MIDI=1`.
- Hardware is the source of truth for mapped registers the dump actually
  returns. The session keeps a full shadow plus local-only fields the dump
  does not restore: playback stereo, mute, width, FX send, phase, M/S Proc.,
  and channel names. Playback mix sends are also local after a host write,
  because the card does not report `MIX_LEVEL`. `RestoreHint` is reapplied
  after every refresh dump.
- `Session::snapshot()` exposes typed input, output, and playback strips, mix
  sends in UI units, and converted globals. The raw register map stays
  available.
- Writes are fire-and-forget. For registers the card echoes, success is the
  later register echo, same as oscmix. A write with no echo after 500 ms
  emits `Event::StaleWrite`. Mix writes update the local mix matrix before
  the card write. Every other control write, including Dynamics, mute,
  stereo, EQ, 48V, and reflevel, updates the local snapshot first and then
  writes the card. A later card echo may still confirm those values. Until
  that echo, or 500 ms, a disagreeing register read is ignored so a stale
  dump cannot flip the local value back. That hold exists because some
  reads do not match the last write: opening Dynamics meter demand refreshes
  every register, and a dump that still had Dynamics off overwrote a local
  toggle until the hold was added. Room EQ writes `0x3400` and dumps
  `0x35D0`; a local write updates both, and a disagreeing dump of the read
  register is ignored until the card echo or 500 ms. On this card a
  `0x3400` write did not stick; the same value written to `0x35D0` did.
- Channel peak/RMS meters are requested only while `MeterDemand.channel_meters`
  is set. Dynamics meters, autolevel meters, and DURec status are re-read by
  refresh only while those demand flags are set. The `0x3F00` serial heartbeat
  still runs while connected.
- `open` waits until the refresh dump stops growing (`dump_settle`, default
  150 ms) or `refresh_timeout` (default 5 s). A live UCX II streams the dump
  as many one-register SysEx frames; clock registers `0x3064` and `0x3065`
  often arrive after about two seconds. Room EQ dump registers at `0x35D0`
  sit in that late group.
- MIDI I/O failure closes the port, retries the same device, refreshes, and
  restores meter demand. Idle nonblocking reads (`EAGAIN`, including the
  `alsa` crate's raw errno `-11`) are not treated as disconnects.
- No OSC, no audio streaming, no Fireface 802.

## MIDI port

The control path is the UCX II MIDI Streaming interface, not USB audio
control requests.

| Item | Value |
| --- | --- |
| ALSA raw name | `hw:{card},{device},1` |
| Kernel node | `/dev/snd/midiC{card}D{device}` |
| Match | `Fireface UCX II` or `Fireface UCX II (serial)…` |
| Example | `Fireface UCX II (24215988) Port` on `hw:3,0,1` |

`amidi -l` shows both `,0` and `,1`. oscmix and this crate use the port whose
subdevice ends in `,1`. The sequencer equivalent is port 1 of the Fireface
UCX II client. The crate uses raw MIDI only.

The node is exclusive. If `oscmix` or another client already owns
`/dev/snd/midiC3D0`, open fails with `Device or resource busy`.

Permission failures name the MIDI device node.

## SysEx framing

Every RME packet is:

```
F0  00 20 0D  10  <sub-id>  <payload…>  F7
```

| Field | Value |
| --- | --- |
| Manufacturer | `0x200d`, encoded as the 3-byte form `00 20 0D` |
| Device id | `0x10` |
| Payload | 7-bit bytes; register packets use groups of 5 |

Receive reassembly matches oscmix `midiread`: skip non-SysEx bytes, emit
complete `F0`…`F7` frames, hold a partial frame across reads, drop a frame
larger than 8192 bytes.

Each 5-byte group unpacks with `getle32_7bit` / `unpack_7bit` into one 32-bit
word. Payload length on register packets is a multiple of 5.

### Register word

A register write or echo is one 32-bit word:

- bits 0..15: value
- bits 16..30: register (`reg & 0x7fff`)
- bit 31: inverted even parity of the other bits

`setreg` in oscmix and `tools/regtool.c` agree on this layout. The crate
checks parity on receive and drops a bad word. oscmix itself ignores incoming
parity; `regtool` checks it.

Value is sign-extended from 16 bits.

Golden write of refresh `0x3E04 = 0x67CD`:

```
F0 00 20 0D 10 00  4D 4F 11 70 0B  F7
```

### Send sub-ids

| sub-id | Use |
| --- | --- |
| 0 | Register write |
| 2 | Empty packet requesting peak/RMS meters |
| 3 | Output loopback (`val << 7 \| output`) |
| 4 | EQ/dynamics record flag |

### Receive sub-ids

| sub-id | Meaning |
| --- | --- |
| 0 | Register dump or update |
| 1 | Input meters, post-FX stored |
| 2 | Playback meters |
| 3 | Output meters, post-FX stored |
| 4 | Input pre-FX meters (stored; UI may show pre or post) |
| 5 | Output pre-FX meters (stored) |

## What the host sends

### Refresh

Write register `0x3E04` with value `0x67CD`. The interface answers with a
register dump. The dump is not one packet: a live UCX II typically replies
with many 12-byte sub-id 0 frames, one register word each. A full dump is on
the order of 2500 registers and takes a few seconds. Observed dumps on this
card returned 2595 unique registers.

`open` sends refresh and waits until the dump settles. `--dump` uses that
same wait, so the printed snapshot includes clock registers.

There is no single-register read opcode. The protocol is write plus dump or
echo. Wiki marks UCX II `0x3E03` / `0x3E05` as `?`; this crate does not send
them.

### Register write

One sub-id 0 packet per register. Examples:

| Action | Register | Value |
| --- | --- | --- |
| Refresh | `0x3E04` | `0x67CD` |
| Heartbeat | `0x3F00` | serial `0..15` |
| Input mute | channel block | 0 or 1 |
| Mix dB | `0x2000 \| (out << 6) \| in` | tenths of dB, bit 15 clear |
| Mix pan | same | pan, bit 15 set |
| Mix linear | `0x4000 \| (out << 6) \| idx` | packed linear gain |
| Name | `0x3200 + (channel << 3)` | six little-endian 16-bit words |
| Room EQ oscmix write | `0x3400 + (out << 5)` | … |
| Room EQ dump / this-card write | `0x35D0 + (out << 5)` | … |
| Control Room Main Out | `0x3050` | pair `0..9`, or `-1` for None |
| Control Room Mono | `0x3051` | 0 or 1 |
| Control Room Mute Enable | `0x3053` | 0 or 1 |
| Control Room Dim Reduction | `0x3054` | tenths of dB, `-650..0` |
| Control Room Dim | `0x3055` | 0 or 1 |
| Control Room Recall | `0x3056` | tenths of dB, `-650..0` |
| DURec play/stop/record | `0x3E9A` | `0x8123` / `0x8120` / `0x8122` |
| DURec delete | `0x3E9B` | `0x8000 \| index` |
| DURec file select | `0x3E9C` | `0x8000 \| index` |

Playback mix sources use `MIX_LEVEL` with index remapped by `idx += 0x20 - 20`.
Incoming mix reports use the `0x2000` dB/pan space, hardware inputs only.
Playback mute has no channel register: mute clears that source’s mix sends and
FX sends, and unmute restores the saved levels. Playback FX send is the mix
slot `0x47A0 + channel` (left) and `0x47E0 + channel` (right), packed like
`MIX_LEVEL`. Playback phase invert writes a negative mix and FX-send gain.
Playback M/S Proc. is applied to the stereo pair’s mix coefficients.

`0x3052` is unused in oscmix (`UNKNOWN`, comment `phones source?`) and in
this crate.

### Heartbeat

While connected the crate writes `0x3F00` every 100 ms with a serial cycling
`0..15`, matching oscmix `handletimer`. This is keepalive, not a UI control.
Wiki marks `0x3F00` `[W]`.

### Meter request

Empty SysEx sub-id 2. oscmix sends this every 100 ms unless `-l`. The crate
sends it only while channel meters are demanded, about every 80 ms.

## Replies from the interface

### Refresh dump

After `0x3E04 = 0x67CD`, the UCX II streams sub-id 0 register words. Observed
on a live card:

- Early frames are channel-block registers (`reg < 0x1000`).
- Clock `0x3064` / `0x3065`, mix `0x2000`, and other globals often arrive
  after about two seconds.
- Dynamics meters `0x3180`, autolevel meters `0x3380`, and DURec
  `0x3580`/`0x3581` can arrive later still, around three seconds.
- Dump-done `0x2FC0` arrived. Clock `0x3065` was sample-rate index 2
  (48000 Hz) on the dumps that recorded it.
- Hardware-input mix labels arrived: 400 registers at `0x2000` (20 outputs ×
  20 inputs). Phones 7 labels `0x2180`–`0x2193` and Phones 8 labels
  `0x21C0`–`0x21D3` arrived. Playback mix-label slots such as `0x21A0` and
  `0x21E1` did not.
- No register in `0x4000`–`0x44FF` arrived. Playback Analog 1 → Phones 7
  (`0x41A0`) and Playback Analog 2 → Phones 8 (`0x41E1`) were absent, as
  were the nearby crosspoints `0x41A1` and `0x41E0`.
- Output volume is readable. Phones 7/8 volume `0x0680` / `0x06C0` dumped
  independently of the missing playback send.
- One dump recorded `0x307A` CC mode = 1 and `0x307B` CC mix = 1.
- Room EQ is reported from the read base `0x35D0 + (out << 5)`, not the
  oscmix write base `0x3400`. Enable dump `0x35D1` was `50` on Analog 1
  through Analog 6.

The dump does not restore playback stereo or channel names. The crate keeps
those locally and reapplies `RestoreHint` after the dump.

Clock sample rate `0x3065` is an index into
`32000, 44100, 48000, 64000, 88200, 96000, 128000, 176400, 192000`.
Index `2` is 48000 Hz. A snapshot taken before `0x3065` arrives still shows
the default `0 Hz`.

### Host readback gaps

These are the registers and fields this card does not communicate back, or
does not communicate in a usable form. Wiki and oscmix are cited where they
agree; a live dump is cited where this session actually read the card.

| Field | Host write | What refresh / echo returned | Source |
| --- | --- | --- | --- |
| Playback and input mix coefficients | `MIX_LEVEL` `0x4000`–`0x44FF` | Nothing. Zero words in that range. A `MIX_LEVEL` write is not echoed. | Observed on this card in class-compliant dumps. Same hole in a driver-mode capture of this unit: those addresses appear only as host writes. Wiki marks `0x4000` `[W]`. oscmix issue 29: dump has the input mix matrix, not playback mix. |
| Hardware-input mix labels | `0x2000` dB/pan, inputs only | 400 input labels. Playback slots in the `0x2000` blocks are absent. | Observed. Wiki lists `0x2000` as mix *n* input 1–20 only. |
| Playback FX send | `0x47A0 + ch`, `0x47E0 + ch` | Crate and mixer treat these as unreadable. | Wiki lists the addresses and does not mark them `[W]`. This session’s live dumps counted `0x4000`–`0x44FF` and did not publish a `0x47A0` present/absent list. **Unconfirmed** on this card’s dump. |
| Playback stereo, mute, phase, M/S, width | Mix coefficients / local flags | Dump does not restore them. | Crate `RestoreHint` and oscmix local cache. Playback stereo restore from the dump was not re-checked as a raw address list this session. |
| Channel names | `0x3200 + (channel << 3)` | Dump may omit them. Crate `is_write_only` includes `Name`. | Markdown and crate already treated names as unrestored. Wiki marks `0x3200` `[RW]`. This session did not dump-check names. **Unconfirmed** whether this card returns them. |
| Room EQ | oscmix writes `0x3400` | Dump is `0x35D0`. On this card `0x3400` writes did not stick; `0x35D0` writes did. Enable dump `0x35D1` = `50` on Analog 1–6. | Observed. Wiki documents dump addresses at `0x35D0` and enable `0=off 1=on`. oscmix `ctltoreg` still writes `0x3400`. |
| Heartbeat | `0x3F00` | Wiki `[W]`. Crate notes heartbeat writes may also be echoed. | Echo of `0x3F00` on this card was not re-measured this session. |

Readable related values that are not the missing send: Phones output volume,
and playback/output peak meters while audio is playing. Meters do not return
the stored mix-send value, pan, or width.

Driver mode uses vendor bulk endpoints instead of MIDI SysEx, with the same
32-bit register word and the same 2595-register dump. It is not a second
mixer protocol with extra readable playback registers.

### Register echo

After a host write, the interface normally echoes the same register and value
as a sub-id 0 word. The crate treats that echo as confirmation and updates
the model. There is no separate ACK packet.

Exceptions observed or documented:

- A `MIX_LEVEL` write in `0x4000`–`0x44FF` is not echoed. Driver-mode capture
  of this card: 888 mix-coefficient writes, zero IN words of the same
  register within 100 ms.
- Room EQ: a write to `0x3400` is the oscmix address. On this card that write
  did not change the later `0x35D0` dump. Analog 1 delay stayed `250` and
  enable stayed `50` after a `0x3400` write. The same delay write to `0x35D0`
  stuck.

Heartbeat writes to `0x3F00` may also be echoed.

### Meters

A meter request (sub-id 2) is answered with sub-id 1..5 packets. Each channel
is three 32-bit words: RMS low, RMS high, peak.

Conversion, matching oscmix `handlelevels`:

- peak dB = `20 * log10((peak >> 4) / 2^23)`
- RMS dB = `10 * log10(rms / 2^54)`
- clip bit is `peak & 1` (and the pre-FX peak, when both are stored)

Pre-FX packets (sub-id 4 and 5) are stored. Post-FX packets (1 and 3) publish
both pre and post values. Playback meters (sub-id 2) have no separate pre-FX
pair.

Observed while checking playback mix readback: Playback Analog 1/2 peaks
about −13.8 / −13.9 dB, and Phones 7/8 post-FX peaks about the same, while
Phones volume sat at −32.4 dB. That shows audio on the phones path. It is
not a mix-coefficient read.

Dynamics and autolevel meters are register pairs at `0x3180` and `0x3380`.
Each word holds two 8-bit meters. They are not part of the sub-id 2 peak/RMS
stream.

### Errors and ignored traffic

The interface does not send a typed error SysEx for a rejected write. The
crate surfaces host-side failures:

| Condition | Result |
| --- | --- |
| No matching port | `NoMatchingPort` |
| Open failed, busy, permissions | `OpenFailed` naming `/dev/snd/midiC*D*` |
| Unplug or I/O error | disconnect, then reconnect if enabled |
| Malformed SysEx | drop the frame, keep the session |
| Bad register parity | drop that word, keep the session |
| Unknown sub-id | ignore |
| Dump never settles | `RefreshTimeout` |
| Write with no echo | `Event::StaleWrite` |

Non-SysEx MIDI is skipped. A frame larger than 8192 bytes is dropped.

The crate emits `Event::StaleWrite` when a pending write’s register is still
unseen after 500 ms. `MIX_LEVEL` addresses are never in the dump, so a
playback mix write with no echo is a StaleWrite candidate.

## Register map notes

From `device_ffucxii.c`:

- 20 inputs, 20 outputs. Channel blocks are 64 registers; index `reg >> 6`.
- Output blocks start at index 20. Offsets below `0x0C` decode as output
  controls.
- Offset `0x09` is 48V on Mic/Line 1–2 and reflevel on other analog inputs.
- Mix dB/pan: `0x2000 | (out << 6) | in` for hardware inputs only.
- Mix linear write: `0x4000 | (out << 6) | idx`, playback index remapped.
- Names: write `0x3200 + (channel << 3)`. The dump may omit them.
- Refresh `0x3E04`, heartbeat `0x3F00`.
- Room EQ write base in oscmix is `0x3400 + (out << 5)`. Dump/read base is
  `0x35D0 + (out << 5)`. Enable is offset `0x01` (`0x3401` / `0x35D1`).

Phones 7–8 reflevel names are `Low` / `High`. Analog outputs 1–6 use
`+4dBu` / `+13dBu` / `+19dBu`. Wiki lists Phones reflevel as `0=+4dBu,
1=+19dBu`; oscmix and this crate use Low/High. That wiki/oscmix mismatch was
not re-tested on the jack this session.

### Room EQ

Wiki dump map, output 1: delay `0x35D0`, enable `0x35D1` (`0=off 1=on`), then
nine bands through `0x35EF`. Output *n* starts at `0x35D0 + (n << 5)`.

Observed on this card:

- Writes to `0x3400` did not stick. Writes to `0x35D0` did.
- Enable dump `0x35D1` was `50` on Analog 1–6. Treat enable as off only for
  dump `0` and on only for dump `1`. Any other dump value is not an enable
  bit.
- Analog 1 delay dump stayed at raw `250` after a `0x3400` write that did
  not stick.

The mixer reads dump `0`/`1` as off/on and keeps a saved enable when the
dump is any other value. The crate snapshot still exposes the raw register;
`ctl_bool` treats any non-zero as true, so a raw crate read of enable `50`
looks on.

Wiki delay scale is `int*100, 0.00ms–42.5ms`, the same `int*100` notation as
volume cal and reverb room scale. One raw count is 0.01 ms. The UFX II wiki
page says the same: `1/100 fixed point, 0.00ms-42.50ms`. oscmix still uses
scale `0.001` with max 425. The crate now uses scale `0.01`, so raw `606` is
6.06 ms. The User's Guide says 0…42 ms in steps of 0.01 ms. The mixer delay
slider uses that range and step. Raw delay `250` was observed, which is
2.50 ms on the wiki scale.

### Control Room

oscmix and this crate:

| Control | Register | Card value |
| --- | --- | --- |
| Main Out | `0x3050` | pair index `0..9`, or `-1` for None |
| Mono | `0x3051` | bool |
| (unused) | `0x3052` | oscmix `UNKNOWN` |
| Mute Enable | `0x3053` | bool |
| Dim Reduction | `0x3054` | 0.1 dB, `−650..0` |
| Dim | `0x3055` | bool |
| Recall | `0x3056` | 0.1 dB, `−650..0` |

Wiki lists `3050` as `0=1/2 … 9=19/20` and does not list None. Wiki lists
`3052` as `phones source?`. The class-compliant set has Recall volume and no
Recall on/off register.

RME manual: Control Room Main Out is the hardware pair the VOLUME knob
follows; default Analog 1/2. Dim, Recall, and Mono apply to that pair.

Observed / confirmed:

- User confirmed Mono, and that changing Main Out changes what the hardware
  VOLUME knob controls.

Unconfirmed / undocumented in the manual, oscmix, wiki, and this session:

- What the jack, VOLUME knob, Dim, Mono, or Recall do when Main Out is None.
- What Mute Enable changes about mute, and what is heard when it is on or
  off. Wiki only says `0=off, 1=on`. The guide lists Mute Enable as a
  remappable key beside a separate Main Mute action.
- Whether moving Recall immediately changes Main Out level, or only stores
  the level used when Recall is activated.
- Live dump values of `0x3050`–`0x3056` on this card were not recorded in
  the session reports.

### Class-compliant mix on power-up

RME manual chapter 36 names the CC Mix presets TotalMix App, **8 Ch. +
Phones**, 8 Ch. Playback, and 20 Ch. Playback. **8 Ch. + Phones** copies
playback 1/2 to Phones, SPDIF, and ADAT 1/2. The German text calls that the
default routing. Chapter 36: internally saved Setups do not include playback
routing. RME forum: in CC mode a default routing is loaded unless TotalMix
overwrites it.

oscmix, wiki, and this crate name value 1 of `0x307B` `6ch + phones`. That
label does not match the UCX II manual’s **8 Ch. + Phones**. Value 1 is
still the phones-copy slot in the wiki (`1=6ch+phones`).

Observed:

- A live dump on this card had `0x307A` = 1 and `0x307B` = 1.
- After a power cycle, meters showed stereo playback on Analog 1/2, Phones
  7/8, SPDIF, and ADAT 1/2, matching **8 Ch. + Phones**. Before the cycle
  the host had sent Playback Analog 1/2 only to Phones 7/8.
- After a later interface shutdown and reconnect, Phones 7/8 stayed silent
  while the mixer still showed the saved Phones send. Playback `MIX_LEVEL`
  is write-only, so the dump cannot correct a stale host matrix. The card
  keeps the power-on map until a host writes playback sends again.

Neither oscmix nor a bare crate refresh rewrites playback mix on connect.

Unconfirmed:

- A live re-read of `0x307B` after that particular power cycle. MIDI was
  left alone for that investigation.
- Whether input mix, gains, and output volumes also reset. The meter report
  only describes playback appearing on extra outputs. CC Mix is specified as
  playback-only.
- The numeric factory default of `0x307B`. One earlier dump read 1.

### Output mute register

Wiki and oscmix document output mute at channel offset `0x02` (`0x0682` /
`0x06C2` on Phones 7/8), `0=off, 1=on`. A driver-mode dump of this card
returned all 20 output mute registers as `0`. TotalMix restored those bits
to `0` in that capture and never set mute on.

The user muted Output Phones 7/8, the mute control lit, and the jack still
played. Whether the DSP applies the output mute bit is **unconfirmed** by a
controlled listen in the session reports. The register exists, dumps, and is
writable.

## Session behaviour

1. Discover `hw:X,Y,1`.
2. Open capture and playback on that name.
3. Send refresh `0x3E04 = 0x67CD`.
4. Apply incoming sub-id 0 words, reapply restore hints, wait until the dump
   settles.
5. Keep the `0x3F00` heartbeat. Request peak/RMS meters only while channel
   meter demand is on. Refresh dynamics, autolevel, or DURec blocks only
   while those demand flags are on.
6. On I/O failure: close, mark disconnected, retry the same port, refresh,
   restore meter demand. Retry opens a port only after discovery lists that
   card again. A remembered `hw:X,Y,Z` name is not opened while the card is
   absent. The mixer host turns this in-session retry off, drops the lost
   session, and opens a new one after the card is present.

`snapshot()` and `subscribe()` read the model. `set`, `set_mix`, `set_stereo`,
`set_name`, `refresh`, `durec`, `loopback`, and `eqd_record` write hardware.

A refresh after reconnect still does not return playback `MIX_LEVEL`. Host
software that needs the last playback routing has to write those sends again.
On power-up in class-compliant mode the card loads the CC Mix copy preset
unless the host does that write.

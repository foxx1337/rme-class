# Fireface UCX II crate and MIDI SysEx protocol

This note records the decisions in `crates/rme-ucxii` and the USB MIDI SysEx
traffic the crate exchanges with a Fireface UCX II in class-compliant mode.
Register maps and packet layout follow `/home/foxx/src/c/oscmix`
(`device_ffucxii.c`, `oscmix.c`, `sysex.c`, `main.c`, `tools/regtool.c`).
The crate does not speak OSC.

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
- Hardware is the source of truth for mapped registers. The session keeps a
  full shadow plus local-only fields the dump does not restore: playback
  stereo, mute, width, FX send, phase, M/S Proc., and channel names.
  `RestoreHint` is reapplied after every refresh dump.
- `Session::snapshot()` exposes typed input, output, and playback strips, mix
  sends in UI units, and converted globals. The raw register map stays
  available.
- Writes are fire-and-forget. Success is the later register echo, same as
  oscmix. A write with no echo after 500 ms emits `Event::StaleWrite`.
  Mix writes update the local mix matrix before the card write. Every
  other control write, including Dynamics, mute, stereo, EQ, 48V, and
  reflevel, updates the local snapshot first and then writes the card. A
  later card echo may still confirm those values. Until that echo, or
  500 ms, a disagreeing register read is ignored so a stale dump cannot
  flip the local value back. Room EQ writes `0x3400` and dumps `0x35D0`;
  a local write updates both, and a disagreeing dump of the read register
  is ignored until the card echo or 500 ms.
- Channel peak/RMS meters are requested only while `MeterDemand.channel_meters`
  is set. Dynamics meters, autolevel meters, and DURec status are re-read by
  refresh only while those demand flags are set. The `0x3F00` serial heartbeat
  still runs while connected.
- `open` waits until the refresh dump stops growing (`dump_settle`, default
  150 ms) or `refresh_timeout` (default 5 s). A live UCX II streams the dump
  as many one-register SysEx frames; clock registers `0x3064` and `0x3065`
  often arrive after about two seconds.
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
the order of 2500 registers and takes a few seconds.

`open` sends refresh and waits until the dump settles. `--dump` uses that
same wait, so the printed snapshot includes clock registers.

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
| Room EQ write | `0x3400 + (out << 5)` | … |
| DURec play/stop/record | `0x3E9A` | `0x8123` / `0x8120` / `0x8122` |
| DURec delete | `0x3E9B` | `0x8000 \| index` |
| DURec file select | `0x3E9C` | `0x8000 \| index` |

Playback mix sources use `MIX_LEVEL` with index remapped by `idx += 0x20 - 20`.
Incoming mix reports use the `0x2000` dB/pan space, hardware inputs only.
Playback mute has no channel register: mute clears that source’s mix sends and
FX sends, and unmute restores the saved levels. Playback FX send is the mix
slot `0x47A0 + channel` (left) and `0x47E0 + channel` (right), packed like
`MIX_LEVEL`. Playback phase invert writes a negative mix and FX-send gain.
Playback M/S Proc. is applied to the stereo pair’s mix coefficients. The card
does not return playback mix, FX send, phase, or M/S.

### Heartbeat

While connected the crate writes `0x3F00` every 100 ms with a serial cycling
`0..15`, matching oscmix `handletimer`. This is keepalive, not a UI control.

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
- Room EQ is reported from the read base `0x35D0 + (out << 5)`, not the write
  base `0x3400`. A write still stores both registers locally. Some firmware
  keeps a Room EQ write only when the same value is also written to `0x35D0`.
  The enable dump is 0 or 1 on a normal card. This unit dumps 50 there, which
  is not an enable value.

The dump does not restore playback stereo or channel names. The crate keeps
those locally and reapplies `RestoreHint` after the dump.

Clock sample rate `0x3065` is an index into
`32000, 44100, 48000, 64000, 88200, 96000, 128000, 176400, 192000`.
Index `2` is 48000 Hz. A snapshot taken before `0x3065` arrives still shows
the default `0 Hz`.

### Register echo

After a host write, the interface normally echoes the same register and value
as a sub-id 0 word. The crate treats that echo as confirmation and updates
the model. There is no separate ACK packet.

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

## Register map notes

From `device_ffucxii.c`:

- 20 inputs, 20 outputs. Channel blocks are 64 registers; index `reg >> 6`.
- Output blocks start at index 20. Offsets below `0x0C` decode as output
  controls.
- Offset `0x09` is 48V on Mic/Line 1–2 and reflevel on other analog inputs.
- Mix dB/pan: `0x2000 | (out << 6) | in` for hardware inputs only.
- Names: write `0x3200 + (channel << 3)`. The dump may omit them.
- Refresh `0x3E04`, heartbeat `0x3F00`.

Phones 7–8 reflevel names are `Low` / `High`. Analog outputs 1–6 use
`+4dBu` / `+13dBu` / `+19dBu`.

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

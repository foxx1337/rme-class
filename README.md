# rme-class

Linux control for RME Fireface interfaces in USB class-compliant mode.

The first device crate is [`rme-ucxii`](crates/rme-ucxii): Fireface UCX II over USB MIDI SysEx. There is no OSC daemon.

```
cargo test
```

`cargo test` does not need a sound card. Optional hardware tests run when `RME_UCXII_MIDI=1`.

The gpui mixer UI is a later crate.

# rme-class

Linux control for RME Fireface interfaces in USB class-compliant mode.

The work here is based on [oscmix](https://github.com/michaelforney/oscmix).

The first device crate is [`rme-ucxii`](crates/rme-ucxii): Fireface UCX II over USB MIDI SysEx. There is no OSC daemon.

```
cargo test
```

`cargo test` does not need a sound card. Optional hardware tests run when `RME_UCXII_MIDI=1`.

Reusable volume faders live in [`rme-mixer-ui`](crates/rme-mixer-ui). Review them with:

```
cargo run -p rme-mixer-ui --bin ui-test
```

`rme-class` with no arguments, or with `--mixer`, opens the mixer. `--list` lists matching MIDI ports. `--dump` prints a typed snapshot.

![rme_class](./doc/rme-class.png)

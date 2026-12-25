//! rme-class: list UCX II MIDI ports, or dump a typed snapshot.

use std::env;

fn usage() {
    eprintln!("usage: rme-class [--dump]");
    eprintln!("  default   list Fireface UCX II MIDI ports");
    eprintln!("  --dump    open the first UCX II, refresh, print typed snapshot");
}

fn list() {
    match rme_ucxii::list_devices() {
        Ok(devices) if devices.is_empty() => {
            eprintln!("no Fireface UCX II MIDI ports found");
        }
        Ok(devices) => {
            for d in devices {
                println!("{d}");
            }
        }
        Err(e) => {
            eprintln!("list_devices: {e}");
            std::process::exit(1);
        }
    }
}

fn dump() {
    let devices = match rme_ucxii::list_devices() {
        Ok(d) => d,
        Err(e) => {
            eprintln!("list_devices: {e}");
            std::process::exit(1);
        }
    };
    let Some(id) = devices.into_iter().next() else {
        eprintln!("no Fireface UCX II MIDI ports found");
        std::process::exit(1);
    };
    println!("{id}");
    let mut opts = rme_ucxii::SessionOptions::default();
    opts.refresh_timeout = std::time::Duration::from_secs(5);
    let session = match rme_ucxii::open_with_options(id, opts) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("open: {e}");
            std::process::exit(1);
        }
    };
    if let Err(e) = session.refresh() {
        eprintln!("refresh: {e}");
        let _ = session.close();
        std::process::exit(1);
    }
    if let Err(e) = session.wait_for_clock() {
        eprintln!("refresh dump incomplete: {e}");
    }
    let snap = session.snapshot();
    print!("{}", rme_ucxii::format_snapshot(&snap));
    if let Err(e) = session.close() {
        eprintln!("close: {e}");
        std::process::exit(1);
    }
}

fn main() {
    let mut args = env::args().skip(1);
    match args.next().as_deref() {
        None => list(),
        Some("--dump") | Some("-d") => {
            if args.next().is_some() {
                usage();
                std::process::exit(2);
            }
            dump();
        }
        Some("-h") | Some("--help") => usage(),
        Some(_) => {
            usage();
            std::process::exit(2);
        }
    }
}

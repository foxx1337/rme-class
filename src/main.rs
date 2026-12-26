//! rme-class: mixer GUI, list UCX II MIDI ports, or dump a typed snapshot.

use std::env;

fn usage() {
    eprintln!("usage: rme-class [--mixer | --list | --dump]");
    eprintln!("  default   open the mixer");
    eprintln!("  --mixer   open the mixer");
    eprintln!("  --list    list Fireface UCX II MIDI ports");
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
    let session = match rme_ucxii::open(id) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("open: {e}");
            std::process::exit(1);
        }
    };
    let snap = session.snapshot();
    print!("{}", rme_ucxii::format_snapshot(&snap));
    if let Err(e) = session.close() {
        eprintln!("close: {e}");
        std::process::exit(1);
    }
}

fn no_extra_args(args: &mut impl Iterator<Item = String>) {
    if args.next().is_some() {
        usage();
        std::process::exit(2);
    }
}

fn main() {
    let mut args = env::args().skip(1);
    match args.next().as_deref() {
        None | Some("--mixer") => {
            no_extra_args(&mut args);
            rme_mixer_ui::mixer::run();
        }
        Some("--list") => {
            no_extra_args(&mut args);
            list();
        }
        Some("--dump") | Some("-d") => {
            no_extra_args(&mut args);
            dump();
        }
        Some("-h") | Some("--help") => usage(),
        Some(_) => {
            usage();
            std::process::exit(2);
        }
    }
}

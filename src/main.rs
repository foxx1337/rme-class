//! Placeholder binary for the rme-class app. The gpui UI is out of scope
//! for the first crate; this lists UCX II MIDI ports.

fn main() {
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

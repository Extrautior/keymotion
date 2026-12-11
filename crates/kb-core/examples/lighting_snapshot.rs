//! Read-only lighting baseline over the USB cable ("04 xx" family).
//!
//! Reads the colours the keys show (`04 F5`, the read the official driver
//! polls; nothing is stored) four times about a second apart, and says
//! whether the lighting looks static or animated and what colours it
//! shows. Red reads back ambiguously (`2r mod 256`), so red is reported as
//! the raw byte. Saves the samples as JSON.
//!
//! cargo run -p kb-core --example lighting_snapshot -- <out.json>

use kb_core::sonix::SonixFf13;
use kb_devices::{ConnectionKind, InterfaceRole, Protocol};
use kb_transport::hid::Hid;
use std::collections::BTreeMap;
use std::time::Duration;

fn main() {
    let out = std::env::args().nth(1);
    let hid = Hid::new().expect("HID");
    let list = hid.interfaces();
    let found = kb_core::classify(&list, &[], |i| hid.report_descriptor_at(&i.path).ok());
    let Some(k) =
        found.keyboards.iter().find(|k| k.connection == ConnectionKind::Usb && k.protocol() == Protocol::SonixFf13)
    else {
        eprintln!("No AK980 PRO on the USB cable. Plug it in and switch the keyboard to wired mode.");
        std::process::exit(1);
    };
    if kb_core::wired_count(&found.keyboards) != 1 {
        eprintln!("More than one keyboard on the cable: refusing.");
        std::process::exit(1);
    }
    println!("Keyboard on the cable, firmware {:04X?}.", k.firmware);
    let iface = k.command.as_ref().expect("command channel");
    let channel = hid.open(iface).expect("open");
    let desc = channel.report_descriptor().expect("descriptor");
    if !kb_core::shape::fits(Protocol::SonixFf13, InterfaceRole::Command, &desc) {
        eprintln!("Unexpected command channel layout: refusing.");
        std::process::exit(1);
    }
    let mut kb = SonixFf13::new(channel);

    let mut samples: Vec<Vec<(u8, [u8; 3])>> = Vec::new();
    for i in 0..4 {
        match kb.read_colors() {
            Ok(c) => samples.push(c),
            Err(e) => eprintln!("read {i} failed: {e}"),
        }
        std::thread::sleep(Duration::from_millis(900));
    }
    if samples.is_empty() {
        eprintln!("No reading.");
        std::process::exit(1);
    }
    // Only LEDs that sit on keys (the model's geometry).
    let leds: Vec<u8> = k.model.geometry.as_ref().map(|g| g.keys.iter().map(|k| k.led).collect()).unwrap_or_default();
    let on_keys = |s: &Vec<(u8, [u8; 3])>| -> Vec<(u8, [u8; 3])> {
        s.iter().copied().filter(|(l, _)| leds.is_empty() || leds.contains(l)).collect()
    };
    let mut changed = 0;
    for w in samples.windows(2) {
        let (a, b) = (on_keys(&w[0]), on_keys(&w[1]));
        changed += a.iter().zip(&b).filter(|(x, y)| x.1 != y.1).count();
    }
    let first = on_keys(&samples[0]);
    let mut colours: BTreeMap<[u8; 3], usize> = BTreeMap::new();
    for (_, c) in &first {
        *colours.entry(*c).or_default() += 1;
    }
    let mut top: Vec<_> = colours.into_iter().collect();
    top.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    println!("Samples: {}. Key colours that changed between samples: {changed}.", samples.len());
    println!("Looks {}.", if changed == 0 { "STATIC" } else { "ANIMATED" });
    println!("Most common colours in the first sample (raw R G B; red is ambiguous):");
    for (c, n) in top.iter().take(6) {
        println!("  {:02X} {:02X} {:02X}  on {n} keys", c[0], c[1], c[2]);
    }
    if let Some(path) = out {
        let report = serde_json::json!({
            "tool": "kb-core example lighting_snapshot (read-only, 04 F5)",
            "firmware": k.firmware.map(|f| format!("{f:04X}")),
            "changed_between_samples": changed,
            "samples": samples.iter().map(|s| s.iter().map(|(l, c)| (l, format!("{:02X}{:02X}{:02X}", c[0], c[1], c[2]))).collect::<Vec<_>>()).collect::<Vec<_>>(),
        });
        match std::fs::write(&path, serde_json::to_string_pretty(&report).unwrap_or_default()) {
            Ok(()) => println!("Saved {path}"),
            Err(e) => eprintln!("not saved: {e}"),
        }
    }
}

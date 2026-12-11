//! Physical knob witness (read-only).
//!
//! Watches the keyboard's Windows Dial collection (passive Raw Input, nothing
//! suppressed) and the default speakers' volume and mute (read only), while
//! the user turns and presses the knob on cue. Writes nothing to the
//! keyboard or to Windows. Saves what it saw as JSON.
//!
//! cargo run -p kb-winsys --example knob_witness -- <label> <out.json>

use kb_winsys::dial::{list_dial_devices, DialEvent, DialObserver};
use std::io::Write;
use std::sync::mpsc;
use std::time::{Duration, Instant};

struct Phase {
    name: &'static str,
    cue: &'static str,
    secs: u64,
}

const PHASES: &[Phase] = &[
    Phase { name: "idle", cue: "Do NOT touch the knob (baseline).", secs: 6 },
    Phase { name: "clockwise", cue: "Turn the knob CLOCKWISE slowly, about 5 clicks.", secs: 10 },
    Phase { name: "counterclockwise", cue: "Turn the knob COUNTER-CLOCKWISE slowly, about 5 clicks.", secs: 10 },
    Phase { name: "press", cue: "PRESS and release the knob 3 times, slowly (about 1 s apart).", secs: 10 },
    Phase { name: "idle-end", cue: "Do NOT touch the knob.", secs: 4 },
];

#[derive(Default)]
struct Tally {
    rotations: Vec<(u64, i32)>,
    presses: Vec<u64>,
    releases: Vec<u64>,
    devices: Vec<String>,
    volume: Vec<(u64, f32, bool)>,
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let label = args.get(1).cloned().unwrap_or_else(|| "unlabelled".into());
    let out = args.get(2).cloned();

    println!("Knob witness ({label}). Read-only: nothing is written to the keyboard or Windows.");
    let devices = list_dial_devices();
    println!("Dial collections found: {}", devices.len());
    for d in &devices {
        println!("  {:04X}:{:04X} {}", d.vid, d.pid, d.path);
    }

    let (tx, rx) = mpsc::channel::<(Instant, String, DialEvent)>();
    let observer = match DialObserver::start(
        Vec::new(),
        Box::new(move |d, e| {
            let _ = tx.send((Instant::now(), format!("{:04X}:{:04X}", d.vid, d.pid), e));
        }),
    ) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("could not watch the dial: {e}");
            std::process::exit(1);
        }
    };
    let mut audio = kb_winsys::Audio::new();
    let start_volume = audio.as_mut().and_then(|a| a.speakers());
    if let Some(v) = &start_volume {
        println!("System volume at start: {:.0}% muted={}", v.level * 100.0, v.muted);
    }

    println!();
    println!("Follow the >>> NOW lines. Press Enter when you are ready to begin...");
    let _ = std::io::stdin().read_line(&mut String::new());

    let mut results = Vec::new();
    for (i, phase) in PHASES.iter().enumerate() {
        println!();
        println!("[{}/{}] Get ready...", i + 1, PHASES.len());
        for n in (1..=3).rev() {
            print!("{n} ");
            let _ = std::io::stdout().flush();
            std::thread::sleep(Duration::from_secs(1));
        }
        while rx.try_recv().is_ok() {}
        println!("\n>>> NOW: {}  ({} s)", phase.cue, phase.secs);
        let t0 = Instant::now();
        let mut tally = Tally::default();
        let mut last_vol: Option<(f32, bool)> = None;
        while t0.elapsed() < Duration::from_secs(phase.secs) {
            while let Ok((at, dev, e)) = rx.try_recv() {
                let ms = at.saturating_duration_since(t0).as_millis() as u64;
                if !tally.devices.contains(&dev) {
                    tally.devices.push(dev.clone());
                }
                match e {
                    DialEvent::Rotate { delta } => tally.rotations.push((ms, delta)),
                    DialEvent::Press => tally.presses.push(ms),
                    DialEvent::Release => tally.releases.push(ms),
                }
            }
            if let Some(v) = audio.as_mut().and_then(|a| a.speakers()) {
                let now = (v.level, v.muted);
                if last_vol != Some(now) {
                    tally.volume.push((t0.elapsed().as_millis() as u64, v.level, v.muted));
                    last_vol = Some(now);
                }
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        let sum: i32 = tally.rotations.iter().map(|r| r.1).sum();
        let vol_changes = tally.volume.len().saturating_sub(1);
        println!(
            "    dial: {} rotation reports (sum {sum}), {} presses, {} releases; system volume changes: {vol_changes}",
            tally.rotations.len(),
            tally.presses.len(),
            tally.releases.len()
        );
        results.push(serde_json::json!({
            "phase": phase.name,
            "devices": tally.devices,
            "rotations_ms_delta": tally.rotations,
            "rotation_sum": sum,
            "presses_ms": tally.presses,
            "releases_ms": tally.releases,
            "system_volume_ms_level_muted": tally.volume,
        }));
    }
    observer.stop();
    let end_volume = audio.as_mut().and_then(|a| a.speakers());
    println!();
    println!("Done. You can stop touching the knob.");
    if let (Some(s), Some(e)) = (&start_volume, &end_volume) {
        println!(
            "System volume: start {:.0}% muted={}, end {:.0}% muted={} (restore it yourself if the knob changed it).",
            s.level * 100.0,
            s.muted,
            e.level * 100.0,
            e.muted
        );
    }
    let report = serde_json::json!({
        "label": label,
        "tool": "kb-winsys example knob_witness (read-only)",
        "dial_devices": devices.iter().map(|d| format!("{:04X}:{:04X} {}", d.vid, d.pid, d.path)).collect::<Vec<_>>(),
        "start_volume": start_volume.as_ref().map(|v| (v.level, v.muted)),
        "end_volume": end_volume.as_ref().map(|v| (v.level, v.muted)),
        "phases": results,
    });
    if let Some(path) = out {
        match std::fs::write(&path, serde_json::to_string_pretty(&report).unwrap_or_default()) {
            Ok(()) => println!("Saved {path}"),
            Err(e) => eprintln!("not saved: {e}"),
        }
    }
}

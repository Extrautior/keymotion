//! One supervised lighting write through the 2.4 GHz receiver.
//!
//! For approved hardware tests only. It:
//! 1. finds the receiver's command channel (MI_03, layout checked);
//! 2. asks the battery (verified, read-only) so the keyboard is awake and
//!    answering; stops if it does not answer;
//! 3. builds ONE candidate `05 10` frame from the arguments and prints it;
//! 4. sends it only after the person at the keyboard types SEND;
//! 5. sends it once (never retried), listens 1.5 s for any reply, asks the
//!    battery again, and saves everything as JSON.
//!
//! cargo run -p kb-core --example receiver_experiment -- \
//!     <label> <mode> <r> <g> <b> <rainbow 0|1> <brightness> <speed> <direction> <out.json>
//!
//! Or one key (candidate `03 04` / `0D 04` frame, decoded from the vendor app):
//!
//! cargo run -p kb-core --example receiver_experiment -- \
//!     key <label> <base|fn> <led index> <hid usage, decimal | default | macro:N> <out.json>
//!
//! Or the whole macro image (candidate `09` pages; replaces EVERY macro on the
//! keyboard), one macro in slot 0 typing lowercase letters, or no macros:
//!
//! cargo run -p kb-core --example receiver_experiment -- \
//!     macro <label> <letters | clear> <out.json>
//!
//! Or the settings batch (candidate `07 10`; values as the AJAZZ app stores them):
//!
//! cargo run -p kb-core --example receiver_experiment -- \
//!     settings <label> <fn_switch> <sleep_time> <key_respondtime> <alt-tab 0|1> <alt-f4 0|1> <win 0|1> <out.json>
//!
//! Further candidates (one approved test each):
//!
//!     perkey <label> <led> <r> <g> <b> <brightness 0-5> <out.json>   lighting mode 8 + `14` colour table (only <led> lit)
//!     music <label> <fore> <back> <level> <out.json>                 30 `0B 1C` frames, ~3 s, moving columns
//!     keymap <label> <base|fn> <led> <hid usage | default> <out.json> whole layer (`10`/`12`, 21 pages), every other key default
//!     clock <label> <out.json>                                        `0C 10` with the PC's local time
//!
//! Several frames go in order, each only after the previous one was echoed;
//! the first frame without an echo stops the rest. Macro pages are the
//! exception: the vendor app ignores their replies (`0x42e1bf`–`0x42e1c9`), so
//! each page waits up to 200 ms for a reply, which is logged, and the next
//! page follows either way.

use kb_core::receiver::{open_channel, Receiver};
use kb_protocol::receiver::{self as proto, LightingCandidate};
use kb_protocol::sonix::keymap::{KeyAction, Layer, MacroPlay};
use kb_protocol::sonix::macros::{macro_data, MacroStep, StepKind};
use kb_transport::hid::{hex, Hid};
use std::io::Write;
use std::time::{Duration, Instant};

fn arg(args: &[String], i: usize, what: &str) -> u8 {
    args.get(i).and_then(|s| s.parse().ok()).unwrap_or_else(|| {
        eprintln!("missing or invalid {what} (argument {i})");
        std::process::exit(2);
    })
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let (label, settings, frames, out) = match args.get(1).map(String::as_str) {
        Some("key") => {
            let (l, s, f, o) = key_args(&args);
            (l, s, vec![f], o)
        }
        Some("macro") => macro_args(&args),
        Some("perkey") => {
            if args.len() != 9 {
                eprintln!("usage: perkey <label> <led> <r> <g> <b> <brightness> <out.json>");
                std::process::exit(2);
            }
            let led = arg(&args, 3, "led");
            let rgb = [arg(&args, 4, "r"), arg(&args, 5, "g"), arg(&args, 6, "b")];
            let bright = arg(&args, 7, "brightness");
            let table = kb_protocol::sonix::per_key_table([(led, rgb)]).unwrap_or_else(|e| {
                eprintln!("invalid: {e}");
                std::process::exit(2);
            });
            let frames = proto::per_key_frames(bright, &table).unwrap_or_else(|e| {
                eprintln!("invalid: {e}");
                std::process::exit(2);
            });
            (
                args[2].clone(),
                format!("per-key: LED {led} = {rgb:?}, others off, brightness {bright}"),
                frames,
                args[8].clone(),
            )
        }
        Some("music") => {
            if args.len() != 7 {
                eprintln!("usage: music <label> <fore> <back> <level> <out.json>");
                std::process::exit(2);
            }
            let (fore, back, level) = (arg(&args, 3, "fore"), arg(&args, 4, "back"), arg(&args, 5, "level"));
            let frames = (0..30u8)
                .map(|t| {
                    let cols: [u8; 21] = std::array::from_fn(|c| {
                        let phase = (t as usize * 3 + c * 12) % 200;
                        (if phase < 100 { phase } else { 200 - phase }) as u8
                    });
                    proto::music_frame(fore, back, level, &cols)
                })
                .collect();
            (
                args[2].clone(),
                format!("music: fore {fore}, back {back}, level {level}, 30 frames"),
                frames,
                args[6].clone(),
            )
        }
        Some("keymap") => {
            if args.len() != 7 {
                eprintln!("usage: keymap <label> <base|fn> <led> <hid usage | default> <out.json>");
                std::process::exit(2);
            }
            let layer = if args[3] == "fn" { Layer::Fn } else { Layer::Base };
            let led = arg(&args, 4, "led");
            let action =
                if args[5] == "default" { KeyAction::Default } else { KeyAction::key(arg(&args, 5, "hid usage")) };
            let table = kb_protocol::sonix::keymap::keymap_table([(led, action)]).unwrap_or_else(|e| {
                eprintln!("invalid: {e}");
                std::process::exit(2);
            });
            let frames = proto::keymap_frames(layer, &table);
            (
                args[2].clone(),
                format!("whole {layer:?} layer: LED {led} = {}, every other key default", args[5]),
                frames,
                args[6].clone(),
            )
        }
        Some("clock") => {
            if args.len() != 4 && args.len() != 5 {
                eprintln!("usage: clock <label> <out.json> [hours ahead 0-12]");
                std::process::exit(2);
            }
            let mut t = kb_core::clock::now();
            if args.len() == 5 {
                let ahead = arg(&args, 4, "hours ahead");
                if ahead > 12 {
                    eprintln!("hours ahead: 0-12");
                    std::process::exit(2);
                }
                // A visibly wrong hour on the same day (wraps within the day).
                t.hour = (t.hour + ahead) % 24;
            }
            let c = proto::ClockCandidate {
                year: t.year,
                month: t.month,
                day: t.day,
                hour: t.hour,
                minute: t.minute,
                second: t.second,
                weekday: t.weekday,
            };
            let Some(frame) = proto::clock_candidate(&c) else {
                eprintln!("date out of range");
                std::process::exit(2);
            };
            (args[2].clone(), format!("clock: {c:?}"), vec![frame], args[3].clone())
        }
        Some("settings") => {
            if args.len() != 10 {
                eprintln!("usage: settings <label> <fn_switch> <sleep_time> <key_respondtime> <alt-tab> <alt-f4> <win> <out.json>");
                std::process::exit(2);
            }
            let (fs, sl, rt) =
                (arg(&args, 3, "fn_switch"), arg(&args, 4, "sleep_time"), arg(&args, 5, "key_respondtime"));
            let locks = [arg(&args, 6, "alt-tab") != 0, arg(&args, 7, "alt-f4") != 0, arg(&args, 8, "win") != 0];
            if fs > 1 || sl > 9 || rt > 9 {
                eprintln!("values out of the range the AJAZZ app uses (fn_switch 0-1, sleep_time/key_respondtime 0-9)");
                std::process::exit(2);
            }
            let settings = format!(
                "settings: fn_switch {fs}, sleep_time {sl}, key_respondtime {rt}, locks alt-tab/alt-f4/win {locks:?}"
            );
            (args[2].clone(), settings, vec![proto::settings_frame(fs, sl, rt, locks)], args[9].clone())
        }
        _ => {
            let (l, s, f, o) = lighting_args(&args);
            (l, s, vec![f], o)
        }
    };
    for f in &frames {
        if let Err(e) = proto::guard_approved_experiment(f, &frames) {
            eprintln!("refused: {e}");
            std::process::exit(2);
        }
    }

    println!("Receiver experiment: {label}");
    println!("{settings}");
    for (i, f) in frames.iter().enumerate() {
        println!("Frame {}/{} (33 bytes): {}", i + 1, frames.len(), hex(f));
    }
    run(label, settings, frames, out);
}

fn macro_args(args: &[String]) -> (String, String, Vec<[u8; proto::WIRE_LEN]>, String) {
    if args.len() != 5 {
        eprintln!("usage: macro <label> <letters | clear> <out.json>");
        std::process::exit(2);
    }
    let slots: Vec<Vec<MacroStep>> = if args[3] == "clear" {
        Vec::new()
    } else {
        if args[3].is_empty() || args[3].len() > 8 || !args[3].bytes().all(|b| b.is_ascii_lowercase()) {
            eprintln!("letters: 1 to 8 of a-z");
            std::process::exit(2);
        }
        let steps = args[3]
            .bytes()
            .flat_map(|b| {
                let code = 0x04 + (b - b'a');
                [MacroStep::new(StepKind::KeyDown, code, 20), MacroStep::new(StepKind::KeyUp, code, 20)]
            })
            .collect();
        vec![steps]
    };
    let data = macro_data(&slots).unwrap_or_else(|e| {
        eprintln!("invalid macro: {e}");
        std::process::exit(2);
    });
    let frames = proto::macro_frames(&data).unwrap_or_else(|e| {
        eprintln!("invalid macro: {e}");
        std::process::exit(2);
    });
    let settings = format!("macro image: slot 0 = {:?}, {} data bytes, {} frames", args[3], data.len(), frames.len());
    (args[2].clone(), settings, frames, args[4].clone())
}

fn key_args(args: &[String]) -> (String, String, [u8; proto::WIRE_LEN], String) {
    if args.len() != 7 {
        eprintln!("usage: key <label> <base|fn> <led index> <hid usage | default> <out.json>");
        std::process::exit(2);
    }
    let layer = match args[3].as_str() {
        "base" => Layer::Base,
        "fn" => Layer::Fn,
        _ => {
            eprintln!("layer must be base or fn");
            std::process::exit(2);
        }
    };
    let index = arg(args, 4, "led index");
    let frame = if args[5] == "default" {
        proto::key_default_frame(layer, index)
    } else if let Some(n) = args[5].strip_prefix("macro:") {
        let slot = n.parse().unwrap_or_else(|_| {
            eprintln!("macro:N needs a slot number");
            std::process::exit(2);
        });
        proto::key_frame(layer, index, KeyAction::Macro { slot, play: MacroPlay::Once })
    } else {
        proto::key_frame(layer, index, KeyAction::key(arg(args, 5, "hid usage")))
    };
    let frame = frame.unwrap_or_else(|e| {
        eprintln!("invalid key: {e}");
        std::process::exit(2);
    });
    let settings = format!("key: layer {layer:?}, LED {index}, action {}", args[5]);
    (args[2].clone(), settings, frame, args[6].clone())
}

fn lighting_args(args: &[String]) -> (String, String, [u8; proto::WIRE_LEN], String) {
    if args.len() != 11 {
        eprintln!("usage: <label> <mode> <r> <g> <b> <rainbow 0|1> <brightness> <speed> <direction> <out.json>");
        std::process::exit(2);
    }
    let label = args[1].clone();
    let l = LightingCandidate {
        mode: arg(args, 2, "mode"),
        rgb: [arg(args, 3, "r"), arg(args, 4, "g"), arg(args, 5, "b")],
        rainbow: arg(args, 6, "rainbow") != 0,
        brightness: arg(args, 7, "brightness"),
        speed: arg(args, 8, "speed"),
        direction: arg(args, 9, "direction"),
    };
    let out = args[10].clone();
    // The same ranges the verified wired family takes (kb-protocol sonix).
    if l.mode > 19 || l.brightness > 5 || l.speed > 5 || l.direction > 3 {
        eprintln!("value out of the known range (mode 0-19, brightness 0-5, speed 0-5, direction 0-3)");
        std::process::exit(2);
    }
    (label, format!("{l:?}"), proto::lighting_candidate(&l), out)
}

fn run(label: String, settings: String, frames: Vec<[u8; proto::WIRE_LEN]>, out: String) {
    let hid = Hid::new().expect("HID");
    let list = hid.interfaces();
    let found = kb_core::classify(&list, &[], |i| hid.report_descriptor_at(&i.path).ok());
    if found.keyboards.iter().any(|k| k.connection == kb_devices::ConnectionKind::Usb) {
        eprintln!("A keyboard is on the USB cable: unplug it and switch the keyboard to 2.4 GHz first.");
        std::process::exit(1);
    }
    let Some(rx) = found.keyboards.iter().find(|k| k.connection == kb_devices::ConnectionKind::Dongle) else {
        eprintln!("no AK980 PRO receiver found");
        std::process::exit(1);
    };
    if rx.units() != 1 {
        eprintln!("more than one receiver: refusing");
        std::process::exit(1);
    }
    let Some(iface) = rx.command.clone() else {
        eprintln!("receiver command channel not identified");
        std::process::exit(1);
    };
    let mut r = Receiver::new(open_channel(&hid, &iface).expect("open receiver channel"));
    let before = r.battery();
    println!("Battery before: {before:?}");
    if before.is_err() {
        eprintln!("The keyboard does not answer through the receiver. Press a key to wake it and run again.");
        std::process::exit(1);
    }
    let mut channel = open_channel(&hid, &iface).expect("open receiver channel");

    println!();
    println!("Type send and press Enter to send {} frame(s) (anything else cancels):", frames.len());
    let mut answer = String::new();
    let _ = std::io::stdin().read_line(&mut answer);
    if !answer.trim().eq_ignore_ascii_case("send") {
        println!("Cancelled. Nothing was sent.");
        std::process::exit(0);
    }

    let mut log = Vec::new();
    let mut confirmed = 0usize;
    // Macro pages and the music stream: the vendor does not stop on a
    // missing reply. Music frames are a live stream: short wait, no stop.
    let music = frames.iter().all(|f| f[1] == 0x0B);
    let paced = music || frames.iter().all(|f| f[1] == 0x09);
    let wait = Duration::from_millis(if music {
        50
    } else if paced {
        200
    } else {
        1500
    });
    for (i, frame) in frames.iter().enumerate() {
        // Anything already waiting is not this frame's reply.
        while let Ok(Some(_)) = kb_core::receiver::ShortPort::read(&mut channel, Duration::ZERO) {}
        let sent_at = Instant::now();
        let write = channel.write_output(frame);
        let mut replies = Vec::new();
        let mut echoed = false;
        while !echoed && sent_at.elapsed() < wait {
            let left = wait.saturating_sub(sent_at.elapsed());
            match kb_core::receiver::ShortPort::read(&mut channel, left) {
                Ok(Some(rep)) => {
                    echoed = rep.len() >= 3 && rep[..3] == frame[1..4];
                    replies.push((sent_at.elapsed().as_millis() as u64, hex(&rep)));
                }
                Ok(None) => break,
                Err(e) => {
                    replies.push((sent_at.elapsed().as_millis() as u64, format!("read error: {e}")));
                    break;
                }
            }
        }
        println!("Frame {}: write {write:?}, echo {echoed}, replies {replies:?}", i + 1);
        log.push(serde_json::json!({ "frame": hex(frame), "write": format!("{write:?}"), "echo": echoed, "replies_ms_hex": replies }));
        if write.is_err() || (!echoed && !paced) {
            println!("No echo for frame {}: the remaining {} frame(s) were NOT sent.", i + 1, frames.len() - i - 1);
            break;
        }
        confirmed += usize::from(echoed);
        // The vendor's spacing between commands (cmd_delaytime 35 ms).
        std::thread::sleep(Duration::from_millis(35));
    }
    println!("Echoed {confirmed} of {} frame(s).", frames.len());
    drop(channel);
    std::thread::sleep(Duration::from_millis(300));
    let after = r.battery();
    println!("Battery after: {after:?}");
    println!();
    println!("Now try the keyboard and tell Claude what happened.");
    let _ = std::io::stdout().flush();

    let report = serde_json::json!({
        "label": label,
        "tool": "kb-core example receiver_experiment",
        "settings": settings,
        "frames": log,
        "confirmed": confirmed,
        "total": frames.len(),
        "battery_before": format!("{before:?}"),
        "battery_after": format!("{after:?}"),
    });
    match std::fs::write(&out, serde_json::to_string_pretty(&report).unwrap_or_default()) {
        Ok(()) => println!("Saved {out}"),
        Err(e) => eprintln!("not saved: {e}"),
    }
}

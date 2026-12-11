//! Builders for the 2.4 GHz frames decoded from the vendor app
//! (`research/WIRELESS-FRAMES.md`) and verified on the user's hardware
//! (`research/WIRELESS-PROTOCOL.md`, 2026-12-10 and 2026-12-11).
//!
//! Every frame here is verified: [`guard`](super::guard) checks its values
//! and lets it out; [`guard_approved_experiment`](super::guard_approved_experiment)
//! stays for the supervised experiment example but has no candidate left.
//!
//! Wire layout: buffer byte 0 is the zero report ID, report byte `i` lives at
//! `wire[i + 1]`, and `wire[32]` is the checksum ([`super::checksum`]).

use super::{checksum, cmd, frame, CHECKSUM_AT, TRAILER, WIRE_LEN};
use crate::sonix::keymap::{self, KeyAction, KEYMAP_LEN, KEYMAP_MAX_IDX};
use crate::sonix::Invalid;

/// Keymap or macro data bytes in one frame (report 3..30).
const DATA: usize = 28;

/// Chunks in a full 576-byte keymap layer (20 full + a 16-byte last chunk).
const KEYMAP_CHUNKS: usize = 21;

/// Short (48-entry) per-key colour table.
const PER_KEY_SHORT_LEN: usize = 192;

/// One remapped key: `03 04 INDEX ENTRY…` (base) or `0D 04 …` (Fn). No
/// `AA 55` trailer. `index` is the key's LED index.
pub fn key_frame(layer: keymap::Layer, index: u8, action: KeyAction) -> Result<[u8; WIRE_LEN], Invalid> {
    if index == 0 || index > KEYMAP_MAX_IDX {
        return Err(Invalid::LedIndex(index));
    }
    let entry = action.encode()?;
    let command = match layer {
        keymap::Layer::Base => cmd::KEY_BASE,
        keymap::Layer::Fn => cmd::KEY_FN,
    };
    Ok(frame(command, |w| {
        w[3] = index;
        w[4..8].copy_from_slice(&entry);
    }))
}

/// Restore one key to its firmware default (`00 00 00 00`).
pub fn key_default_frame(layer: keymap::Layer, index: u8) -> Result<[u8; WIRE_LEN], Invalid> {
    key_frame(layer, index, KeyAction::Default)
}

/// The 21 frames of a full keymap upload, base (`10 1C`) or Fn (`12 1C`).
///
/// Each frame carries 28 table bytes (report 3..30) except the last, which
/// carries 16 (report 3..18) and a size byte of `10`. The wireless table is
/// the same 576-byte, 144-entry table as the wired one (`keymap::keymap_table`),
/// with `AA 55` at bytes 574–575, so the trailer arrives in the last chunk at
/// report 17–18. `table` is copied verbatim; build it with
/// [`crate::sonix::keymap::keymap_table`].
pub fn keymap_frames(layer: keymap::Layer, table: &[u8; KEYMAP_LEN]) -> Vec<[u8; WIRE_LEN]> {
    let first = match layer {
        keymap::Layer::Base => cmd::KEYMAP_BASE,
        keymap::Layer::Fn => cmd::KEYMAP_FN,
    };
    (0..KEYMAP_CHUNKS)
        .map(|chunk| {
            let start = chunk * DATA;
            let end = (start + DATA).min(KEYMAP_LEN);
            let mut w = [0u8; WIRE_LEN];
            w[1] = first[0];
            w[2] = if chunk == KEYMAP_CHUNKS - 1 { cmd::KEYMAP_BASE_LAST[1] } else { first[1] };
            w[3] = chunk as u8;
            w[4..4 + (end - start)].copy_from_slice(&table[start..end]);
            w[CHECKSUM_AT] = checksum(&w);
            w
        })
        .collect()
}

/// Largest macro data the vendor sender accepts (`0xE10` bytes).
pub const MACRO_DATA_MAX: usize = 0xE10;

/// The macro-body frames (`09 1C`), streaming `data` in 28-byte pages.
///
/// `data` is the unpadded directory and records
/// ([`crate::sonix::macros::macro_data`], length `T`). There is always one
/// extra trailer page: `ceil(T / 28) + 1` frames, the last of which is zero
/// padding with `AA 55` at report 29–30 (data bytes 26–27) and `T mod 28` as
/// its size byte. Data longer than [`MACRO_DATA_MAX`] is refused.
pub fn macro_frames(data: &[u8]) -> Result<Vec<[u8; WIRE_LEN]>, Invalid> {
    if data.len() > MACRO_DATA_MAX {
        return Err(Invalid::Macro("macros do not fit in the keyboard's memory"));
    }
    let image = data;
    let full = image.len() / DATA;
    let remainder = image.len() % DATA;
    let pages = full + 1 + usize::from(remainder != 0);
    Ok((0..pages)
        .map(|chunk| {
            let mut w = [0u8; WIRE_LEN];
            w[1] = cmd::MACRO[0];
            w[3] = chunk as u8;
            if chunk == pages - 1 {
                w[2] = remainder as u8;
                // Data byte 26/27 (report 29/30) carry the trailer.
                w[4 + DATA - 2..4 + DATA].copy_from_slice(&TRAILER);
            } else {
                w[2] = cmd::MACRO[1];
                let start = chunk * DATA;
                let end = (start + DATA).min(image.len());
                w[4..4 + (end - start)].copy_from_slice(&image[start..end]);
            }
            w[CHECKSUM_AT] = checksum(&w);
            w
        })
        .collect())
}

/// Per-key colours (verified 2026-12-11): a lighting frame selecting mode
/// `0x80` (user colours; vendor dword `0x80001005` at `0x44bf05`) with
/// `brightness` at report 12, then `14 1C` chunks of the colour table with
/// `AA 55` in the last chunk.
///
/// `table` holds `[LED R G B]` entries: the full 576-byte table (21 chunks,
/// last size `10`) or the short 192-byte one (7 chunks, last size `18`);
/// any other length is rejected. Bytes are copied verbatim, so the caller
/// supplies the `AA 55` trailer in the table's last two bytes.
pub fn per_key_frames(brightness: u8, table: &[u8]) -> Result<Vec<[u8; WIRE_LEN]>, Invalid> {
    if brightness > crate::sonix::MAX_LEVEL {
        return Err(Invalid::Range { field: "brightness", value: brightness, max: crate::sonix::MAX_LEVEL });
    }
    let last_size = match table.len() {
        KEYMAP_LEN => cmd::PER_KEY_TABLE_LAST_FULL[1],
        PER_KEY_SHORT_LEN => cmd::PER_KEY_TABLE_LAST_SHORT[1],
        _ => return Err(Invalid::Macro("per-key table must be 576 or 192 bytes")),
    };
    let chunks = table.len().div_ceil(DATA);
    let mut frames = Vec::with_capacity(chunks + 1);
    frames.push(frame(cmd::LIGHTING, |w| {
        w[4] = crate::sonix::MODE_PER_KEY;
        w[13] = brightness;
        w[18..20].copy_from_slice(&TRAILER);
    }));
    for chunk in 0..chunks {
        let start = chunk * DATA;
        let end = (start + DATA).min(table.len());
        let mut w = [0u8; WIRE_LEN];
        w[1] = cmd::PER_KEY_TABLE[0];
        w[2] = if chunk == chunks - 1 { last_size } else { cmd::PER_KEY_TABLE[1] };
        w[3] = chunk as u8;
        w[4..4 + (end - start)].copy_from_slice(&table[start..end]);
        w[CHECKSUM_AT] = checksum(&w);
        frames.push(w);
    }
    Ok(frames)
}

/// The settings batch: `07 10 00 00 01 TAB F4 WIN fn sleep 00 resp … AA 55`
/// (vendor `0x414290`: dword `0x1007` at wire 1–4, `01` at wire 5).
///
/// `locks` are the vendor's three check boxes, in wire order 6, 7, 8,
/// measured on the keyboard on 2026-12-10: wire 6 disables **Alt+Tab**
/// (tested), wire 7 **Alt+F4** (by elimination), wire 8 the **Win key**
/// (tested). This differs from the earlier static reading of the vendor app.
/// The values are the AJAZZ app's `t_config_data` numbers (`fn_switch`,
/// `sleep_time`, `key_respondtime`) as they are.
pub fn settings_frame(fn_switch: u8, sleep_time: u8, key_respondtime: u8, locks: [bool; 3]) -> [u8; WIRE_LEN] {
    frame(cmd::SETTINGS, |w| {
        w[5] = 0x01;
        w[6] = u8::from(locks[0]);
        w[7] = u8::from(locks[1]);
        w[8] = u8::from(locks[2]);
        w[9] = fn_switch;
        w[10] = sleep_time;
        w[12] = key_respondtime;
        w[18..20].copy_from_slice(&TRAILER);
    })
}

/// The music / live lighting frame: `0B 1C 00 FORE BACK LEVEL` then the 21
/// per-column bytes at reports 6–26, no trailer.
pub fn music_frame(fore: u8, back: u8, level: u8, columns: &[u8; 21]) -> [u8; WIRE_LEN] {
    frame(cmd::MUSIC, |w| {
        w[4] = fore;
        w[5] = back;
        w[6] = level;
        w[7..28].copy_from_slice(columns);
    })
}

#[cfg(test)]
mod tests {
    use super::super::{guard, guard_approved_experiment, Blocked, CANDIDATES, VERIFIED};
    use super::*;
    use crate::sonix::keymap::{keymap_table, Layer};

    /// A verified frame passes the plain guard.
    fn accepted(w: &[u8; WIRE_LEN]) {
        assert_eq!(guard(w), Ok(()), "{w:02X?}");
        assert_eq!(guard_approved_experiment(w, std::slice::from_ref(w)), Ok(()), "{w:02X?}");
    }

    #[test]
    fn key_frame_matches_the_spec() {
        let f = key_frame(Layer::Base, 1, KeyAction::key(0x04)).unwrap();
        assert_eq!(&f[..8], &[0x00, 0x03, 0x04, 0x01, 0x02, 0x00, 0x04, 0x00]);
        assert!(f[8..32].iter().all(|&b| b == 0));
        assert_eq!(f[32], 0x0E);
        assert_eq!(f[32], checksum(&f));

        let fnf = key_frame(Layer::Fn, 3, KeyAction::Disabled).unwrap();
        assert_eq!(&fnf[..8], &[0x00, 0x0D, 0x04, 0x03, 0x05, 0x03, 0x00, 0x00]);
        assert_eq!(fnf[32], 0x1C);
        assert_eq!(fnf[32], checksum(&fnf));

        let d = key_default_frame(Layer::Base, 1).unwrap();
        assert_eq!(&d[..8], &[0x00, 0x03, 0x04, 0x01, 0x00, 0x00, 0x00, 0x00]);
        assert_eq!(d[32], 0x08);

        for w in [&f, &fnf, &d] {
            assert!(!w[..32].windows(2).any(|p| p == TRAILER), "no AA 55 in a key frame");
        }
        // Key frames on both layers are verified.
        for w in [&f, &d, &fnf] {
            assert_eq!(super::super::guard(w), Ok(()));
        }
        // The frames of the hardware test, byte for byte.
        let b = key_frame(Layer::Base, 33, KeyAction::key(0x05)).unwrap();
        assert_eq!(b[32], 0x2F);
        assert_eq!(key_default_frame(Layer::Base, 33).unwrap()[32], 0x28);
        // Values the encoder never produces stay out.
        let resum = |mut w: [u8; WIRE_LEN], at: usize, v: u8| {
            w[at] = v;
            w[32] = checksum(&w);
            w
        };
        for (at, v) in [(3, 0), (3, 200), (4, 0x09), (8, 1), (20, 1)] {
            assert_eq!(
                super::super::guard(&resum(b, at, v)),
                Err(super::super::Blocked::Values(0x03, 0x04)),
                "{at}={v}"
            );
        }
    }

    #[test]
    fn key_frame_rejects_bad_indices() {
        assert_eq!(key_frame(Layer::Base, 0, KeyAction::Default), Err(Invalid::LedIndex(0)));
        assert_eq!(
            key_frame(Layer::Base, KEYMAP_MAX_IDX + 1, KeyAction::Default),
            Err(Invalid::LedIndex(KEYMAP_MAX_IDX + 1))
        );
        assert_eq!(key_default_frame(Layer::Fn, 0), Err(Invalid::LedIndex(0)));
        assert!(key_frame(Layer::Base, 1, KeyAction::Key { mods: 0, code: 0 }).is_err());
    }

    #[test]
    fn keymap_frames_match_the_spec() {
        let table = keymap_table([(1, KeyAction::key(0x04))]).unwrap();
        let frames = keymap_frames(Layer::Base, &table);
        assert_eq!(frames.len(), 21);
        assert_eq!(&frames[0][..4], &[0x00, 0x10, 0x1C, 0x00]);
        assert_eq!(&frames[0][8..12], &[0x02, 0x00, 0x04, 0x00], "entry 1 at table bytes 4..8");
        let last = &frames[20];
        assert_eq!(&last[..4], &[0x00, 0x10, 0x10, 0x14]);
        assert_eq!(&last[18..20], &[0xAA, 0x55], "trailer at report 17-18");
        assert!(last[20..32].iter().all(|&b| b == 0));
        for w in &frames {
            assert_eq!(w[32], checksum(w), "{w:02X?}");
            accepted(w);
        }

        let fnf = keymap_frames(Layer::Fn, &table);
        assert_eq!(&fnf[0][..4], &[0x00, 0x12, 0x1C, 0x00]);
        assert_eq!(&fnf[20][..4], &[0x00, 0x12, 0x10, 0x14]);
    }

    #[test]
    fn macro_frames_match_the_spec() {
        let image = vec![0x11u8; 30];
        let frames = macro_frames(&image).unwrap();
        assert_eq!(frames.len(), 3, "ceil(30/28) data pages + one trailer page");
        assert_eq!(&frames[0][..4], &[0x00, 0x09, 0x1C, 0x00]);
        assert_eq!(&frames[0][4..32], &[0x11; 28]);
        assert_eq!(&frames[1][..4], &[0x00, 0x09, 0x1C, 0x01]);
        assert_eq!(&frames[1][4..6], &[0x11, 0x11]);
        assert!(frames[1][6..32].iter().all(|&b| b == 0));
        let last = &frames[2];
        assert_eq!(&last[..4], &[0x00, 0x09, 0x02, 0x02], "size byte = 30 mod 28");
        assert!(last[4..30].iter().all(|&b| b == 0), "padding page");
        assert_eq!(&last[30..32], &[0xAA, 0x55], "trailer at report 29-30");
        assert_eq!(last[32], 0x0C);
        for w in &frames {
            assert_eq!(w[32], checksum(w), "{w:02X?}");
            assert_eq!(super::super::guard(w), Ok(()));
        }

        // A length that is a multiple of 28 still gets one extra trailer page.
        let exact = macro_frames(&[0x00; 28]).unwrap();
        assert_eq!(exact.len(), 2);
        assert_eq!(&exact[1][..4], &[0x00, 0x09, 0x00, 0x01]);
        assert_eq!(&exact[1][30..32], &[0xAA, 0x55]);
        assert_eq!(macro_frames(&[]).unwrap().len(), 1);
        assert!(macro_frames(&[0; MACRO_DATA_MAX + 1]).is_err());

        // A real macro: pages follow the unpadded length, and the only
        // `AA 55` is the trailer page's.
        use crate::sonix::macros::{macro_data, MacroStep, StepKind};
        let data =
            macro_data(&[vec![MacroStep::new(StepKind::KeyDown, 0x04, 20), MacroStep::new(StepKind::KeyUp, 0x04, 20)]])
                .unwrap();
        let frames = macro_frames(&data).unwrap();
        assert_eq!(frames.len(), data.len().div_ceil(28) + 1);
        assert_eq!(frames.last().unwrap()[2] as usize, data.len() % 28);
        for w in &frames[..frames.len() - 1] {
            assert!(!w.windows(2).any(|p| p == TRAILER), "{w:02X?}");
        }
    }

    #[test]
    fn per_key_frames_match_the_spec() {
        let mut full = [0u8; KEYMAP_LEN];
        full[..4].copy_from_slice(&[7, 1, 2, 3]);
        full[KEYMAP_LEN - 2..].copy_from_slice(&TRAILER);
        let frames = per_key_frames(5, &full).unwrap();
        assert_eq!(frames.len(), 22, "header + 21 chunks");
        let header = &frames[0];
        assert_eq!(&header[..5], &[0x00, 0x05, 0x10, 0x00, 0x80]);
        assert_eq!(header[13], 5, "brightness at report 12");
        assert_eq!(header[4], 0x80, "per-key mode");
        accepted(header);
        assert_eq!(&header[18..20], &[0xAA, 0x55]);
        assert_eq!(&frames[1][..4], &[0x00, 0x14, 0x1C, 0x00]);
        assert_eq!(&frames[1][4..8], &[7, 1, 2, 3]);
        let last = &frames[21];
        assert_eq!(&last[..4], &[0x00, 0x14, 0x10, 0x14]);
        assert_eq!(&last[18..20], &[0xAA, 0x55]);
        for w in &frames[1..] {
            assert_eq!(w[32], checksum(w), "{w:02X?}");
            accepted(w);
        }

        let mut short = [0u8; PER_KEY_SHORT_LEN];
        short[PER_KEY_SHORT_LEN - 2..].copy_from_slice(&TRAILER);
        let frames = per_key_frames(0, &short).unwrap();
        assert_eq!(frames.len(), 8, "header + 7 chunks");
        let last = &frames[7];
        assert_eq!(&last[..4], &[0x00, 0x14, 0x18, 0x06]);
        assert_eq!(&last[26..28], &[0xAA, 0x55], "trailer at report 25-26");
        for w in &frames[1..] {
            assert_eq!(w[32], checksum(w), "{w:02X?}");
            accepted(w);
        }

        assert_eq!(per_key_frames(0, &[0u8; 100]), Err(Invalid::Macro("per-key table must be 576 or 192 bytes")));
    }

    #[test]
    fn settings_frame_matches_the_spec() {
        let f = settings_frame(1, 2, 3, [true, false, true]);
        assert_eq!(&f[..13], &[0x00, 0x07, 0x10, 0x00, 0x00, 0x01, 0x01, 0x00, 0x01, 0x01, 0x02, 0x00, 0x03]);
        assert_eq!(&f[18..20], &[0xAA, 0x55]);
        assert!(f[13..18].iter().chain(&f[20..32]).all(|&b| b == 0));
        assert_eq!(f[32], 0x1F);
        assert_eq!(f[32], checksum(&f));
        assert_eq!(super::super::guard(&f), Ok(()));
        let resum = |mut w: [u8; WIRE_LEN], at: usize, v: u8| {
            w[at] = v;
            w[32] = checksum(&w);
            w
        };
        for (at, v) in [(4, 1), (5, 0), (6, 2), (9, 2), (10, 4), (12, 0), (12, 6), (13, 1), (18, 0), (25, 1)] {
            assert_eq!(
                super::super::guard(&resum(f, at, v)),
                Err(super::super::Blocked::Values(0x07, 0x10)),
                "{at}={v}"
            );
        }
    }

    #[test]
    fn music_frame_matches_the_spec() {
        let columns: [u8; 21] = std::array::from_fn(|i| (i + 1) as u8);
        let f = music_frame(0x0A, 0x0B, 0x64, &columns);
        assert_eq!(&f[..7], &[0x00, 0x0B, 0x1C, 0x00, 0x0A, 0x0B, 0x64]);
        assert_eq!(&f[7..28], &columns[..], "21 column bytes at reports 6-26");
        assert!(f[28..32].iter().all(|&b| b == 0));
        assert_eq!(f[32], 0x87);
        assert_eq!(f[32], checksum(&f));
        accepted(&f);
    }

    /// Resign a frame after changing one byte.
    fn resum(mut w: [u8; WIRE_LEN], at: usize, v: u8) -> [u8; WIRE_LEN] {
        w[at] = v;
        w[CHECKSUM_AT] = checksum(&w);
        w
    }

    #[test]
    fn whole_keymap_pages_check_their_page_and_size() {
        let table = keymap_table([(1, KeyAction::key(0x04))]).unwrap();
        let base = keymap_frames(Layer::Base, &table);
        let fnl = keymap_frames(Layer::Fn, &table);
        // Page and size must pair as the keyboard expects.
        assert_eq!(guard(&resum(base[0], 2, 0x10)), Err(Blocked::Values(0x10, 0x10)));
        assert_eq!(guard(&resum(base[20], 2, 0x1C)), Err(Blocked::Values(0x10, 0x1C)));
        assert_eq!(guard(&resum(base[0], 3, 21)), Err(Blocked::Values(0x10, 0x1C)));
        assert_eq!(guard(&resum(fnl[0], 2, 0x10)), Err(Blocked::Values(0x12, 0x10)));
        assert_eq!(guard(&resum(fnl[20], 2, 0x1C)), Err(Blocked::Values(0x12, 0x1C)));
        assert_eq!(guard(&resum(fnl[20], 3, 21)), Err(Blocked::Values(0x12, 0x10)));
    }

    #[test]
    fn per_key_pages_and_header_check_their_values() {
        let mut full = [0u8; KEYMAP_LEN];
        full[KEYMAP_LEN - 2..].copy_from_slice(&TRAILER);
        let frames = per_key_frames(5, &full).unwrap();
        let header = frames[0];
        // Only the user-colour mode, a real brightness, the trailer, zeros.
        for (at, v) in [(4, 0x7F), (13, 6), (18, 0), (19, 0), (5, 1), (20, 1)] {
            assert_eq!(guard(&resum(header, at, v)), Err(Blocked::Values(0x05, 0x10)), "header byte {at} = {v}");
        }
        // Page 20 is the full table's last; 0x18 belongs to page 6 only.
        assert_eq!(guard(&resum(frames[20], 2, 0x18)), Err(Blocked::Values(0x14, 0x18)));
        assert_eq!(guard(&resum(frames[1], 3, 21)), Err(Blocked::Values(0x14, 0x1C)));
        assert_eq!(guard(&resum(frames[6], 2, 0x10)), Err(Blocked::Values(0x14, 0x10)));
        // Page 6 of a short table is its last (0x18), and that is in range.
        let mut short = [0u8; PER_KEY_SHORT_LEN];
        short[PER_KEY_SHORT_LEN - 2..].copy_from_slice(&TRAILER);
        let short = per_key_frames(0, &short).unwrap();
        assert_eq!(guard(&short[7]), Ok(()));
        assert_eq!(guard(&resum(short[7], 3, 7)), Err(Blocked::Values(0x14, 0x18)));
    }

    #[test]
    fn music_frames_check_their_values() {
        let columns: [u8; 21] = [50; 21];
        let f = music_frame(4, 0, 100, &columns);
        assert_eq!(guard(&resum(f, 3, 1)), Err(Blocked::Values(0x0B, 0x1C)));
        assert_eq!(guard(&resum(f, 28, 1)), Err(Blocked::Values(0x0B, 0x1C)));
        assert_eq!(guard(&resum(f, 31, 1)), Err(Blocked::Values(0x0B, 0x1C)));
    }

    #[test]
    fn dangerous_opcodes_are_refused_by_both_guards() {
        for op in [0x1Fu8, 0x50, 0x51] {
            let mut w = [0u8; WIRE_LEN];
            w[1] = op;
            w[2] = 0x04;
            w[32] = checksum(&w);
            assert!(!VERIFIED.contains(&[op, 0x04]), "{op:02X} is not verified");
            assert!(!CANDIDATES.contains(&[op, 0x04]), "{op:02X} is not a candidate");
            assert_eq!(guard(&w), Err(Blocked::Unknown(op, 0x04)));
            assert!(guard_approved_experiment(&w, std::slice::from_ref(&w)).is_err());
        }
    }
}

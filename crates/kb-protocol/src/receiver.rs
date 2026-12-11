//! The 2.4 GHz receiver's short command family (`0C45:FEFE`, "AJAZZ AK980
//! PRO 2.4G"), as pure functions over bytes.
//!
//! The receiver's command collection is `MI_03`, usage page `FF60`: 32-byte
//! unnumbered output and input reports, no feature report. Windows buffers
//! are 33 bytes: byte 0 is the zero report ID, bytes 1–32 the report. Its
//! `MI_04` sibling (same usage page, 64-byte reports) has no known role and
//! nothing is ever sent to it.
//!
//! Every request carries a checksum at byte 32: the sum of bytes 0–31,
//! modulo 256.
//!
//! **What is verified** (research/WIRELESS-PROTOCOL.md; the four below on
//! 2026-12-11 in owner-approved tests):
//!
//! * Battery `20 01` (2026-12-10, revision `0136`): the reply echoed
//!   `20 01 00`, carried the level at buffer offset 4 (`5C`, 92 %) and
//!   satisfied the same checksum. It only reads.
//! * Global lighting `05 10` (2026-12-10, fw 0106): rainbow, static green,
//!   rainbow again, each echoed `05 10 00` within 23 ms and shown; it
//!   survived a power cycle (stored/flash).
//! * One key frame `03 04` (base) / `0D 04` (Fn): one remapped key, no
//!   trailer; stored, kept through a power cycle.
//! * Macros `09 SIZE PAGE` (one extra trailer page whose size byte is the
//!   image length modulo 28) and the settings batch `07 10`.
//! * Whole layer `10 1C` / `12 1C`: 21 chunks per layer, pages 0–19 of 28
//!   data bytes, the last chunk (`10 10`) 16 bytes with `AA 55` at table
//!   bytes 574–575; stored write, one per layer.
//! * Per-key colours: the header is an ordinary lighting frame selecting
//!   mode 0x80 (user colours), brightness at wire 13; then `14 1C` pages of
//!   `[LED R G B]` entries, the last 0x10 (576-byte table) or 0x18
//!   (192-byte table). Stored write.
//! * Clock `0C 10`: echoes `0C 10 00` and sets the screen clock; stored.
//! * Music / live lighting `0B 1C`: RAM only, no stored write; the stored
//!   effect returns by itself about a second after the stream stops.
//!
//! Every one has a strict structural value check in [`guard`]. Nothing here
//! performs I/O.

/// Bytes of one report as Windows passes it: the zero report ID and 32
/// bytes of report.
pub const WIRE_LEN: usize = 33;

/// Bytes of the report itself, without the report ID.
pub const REPORT_LEN: usize = 32;

/// Where the checksum sits in a Windows buffer.
pub const CHECKSUM_AT: usize = 32;

/// Command bytes (buffer offsets 1 and 2).
pub mod cmd {
    /// Battery level (reads).
    pub const BATTERY: [u8; 2] = [0x20, 0x01];
    /// Global lighting effect (verified; writes, stored on the keyboard).
    pub const LIGHTING: [u8; 2] = [0x05, 0x10];
    /// Keyboard clock (verified; writes the RTC).
    pub const CLOCK: [u8; 2] = [0x0C, 0x10];

    /// One remapped key, base layer (verified).
    pub const KEY_BASE: [u8; 2] = [0x03, 0x04];
    /// One remapped key, Fn layer (verified).
    pub const KEY_FN: [u8; 2] = [0x0D, 0x04];
    /// Full keymap upload, base layer (verified); the last of 21 chunks
    /// carries size byte [`KEYMAP_BASE_LAST`] instead of `1C`.
    pub const KEYMAP_BASE: [u8; 2] = [0x10, 0x1C];
    /// Last chunk of [`KEYMAP_BASE`] (size byte `10`).
    pub const KEYMAP_BASE_LAST: [u8; 2] = [0x10, 0x10];
    /// Full keymap upload, Fn layer (verified); see [`KEYMAP_BASE`].
    pub const KEYMAP_FN: [u8; 2] = [0x12, 0x1C];
    /// Last chunk of [`KEYMAP_FN`] (size byte `10`).
    pub const KEYMAP_FN_LAST: [u8; 2] = [0x12, 0x10];
    /// Macro image pages (verified); the trailer page's size byte is the
    /// image length modulo 28, so the check accepts any second byte up to
    /// `1C` for this opcode.
    pub const MACRO: [u8; 2] = [0x09, 0x1C];
    /// Per-key colour table pages (verified), `[LED R G B]` entries.
    pub const PER_KEY_TABLE: [u8; 2] = [0x14, 0x1C];
    /// Last chunk of a 576-byte per-key table (size byte `10`).
    pub const PER_KEY_TABLE_LAST_FULL: [u8; 2] = [0x14, 0x10];
    /// Last chunk of a 192-byte per-key table (size byte `18`).
    pub const PER_KEY_TABLE_LAST_SHORT: [u8; 2] = [0x14, 0x18];
    /// Settings batch (verified).
    pub const SETTINGS: [u8; 2] = [0x07, 0x10];
    /// Music / live lighting frame (verified; RAM only).
    pub const MUSIC: [u8; 2] = [0x0B, 0x1C];
}

/// Commands the guard lets out: verified on the user's hardware. Adding one
/// here needs a hardware test the user approved, with its evidence noted in
/// research/WIRELESS-PROTOCOL.md.
///
/// Key frames (2026-12-10), macro pages and settings (2026-12-10), the
/// whole layer, per-key colours, the clock and music (2026-12-11) are all
/// in this list. Macro pages vary their second byte (the last page's size),
/// so the guard matches them with `is_macro_page` rather than this list.
pub const VERIFIED: &[[u8; 2]] = &[
    cmd::BATTERY,
    cmd::LIGHTING,
    cmd::CLOCK,
    cmd::KEY_BASE,
    cmd::KEY_FN,
    cmd::KEYMAP_BASE,
    cmd::KEYMAP_BASE_LAST,
    cmd::KEYMAP_FN,
    cmd::KEYMAP_FN_LAST,
    cmd::MACRO,
    cmd::PER_KEY_TABLE,
    cmd::PER_KEY_TABLE_LAST_FULL,
    cmd::PER_KEY_TABLE_LAST_SHORT,
    cmd::SETTINGS,
    cmd::MUSIC,
];

/// Commands with a builder but no hardware evidence: the guard refuses them.
///
/// Empty since 2026-12-11: every builder in this module now has hardware
/// evidence (research/WIRELESS-PROTOCOL.md). The list stays so the
/// verified/candidate split, and the test that they never overlap, remain.
pub const CANDIDATES: &[[u8; 2]] = &[];

mod frames;
pub use frames::{
    key_default_frame, key_frame, keymap_frames, macro_frames, music_frame, per_key_frames, settings_frame,
    MACRO_DATA_MAX,
};

/// The trailer the write frames carry at buffer offsets 18–19.
const TRAILER: [u8; 2] = [0xAA, 0x55];

/// The checksum of a Windows buffer: sum of bytes 0–31, modulo 256.
pub fn checksum(wire: &[u8; WIRE_LEN]) -> u8 {
    wire[..CHECKSUM_AT].iter().fold(0u8, |s, &b| s.wrapping_add(b))
}

fn frame(command: [u8; 2], fill: impl FnOnce(&mut [u8; WIRE_LEN])) -> [u8; WIRE_LEN] {
    let mut w = [0u8; WIRE_LEN];
    w[1] = command[0];
    w[2] = command[1];
    fill(&mut w);
    w[CHECKSUM_AT] = checksum(&w);
    w
}

/// The battery request: `00 20 01 00 … 21`. Only reads.
pub fn battery_request() -> [u8; WIRE_LEN] {
    frame(cmd::BATTERY, |_| {})
}

/// Why a reply was not taken.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ReplyError {
    #[error("reply is {0} bytes; expected {REPORT_LEN} or {WIRE_LEN}")]
    Length(usize),
    #[error("reply to another command ({0:02X} {1:02X} {2:02X})")]
    NotAnEcho(u8, u8, u8),
    #[error("reply checksum {got:02X}, expected {want:02X}")]
    Checksum { got: u8, want: u8 },
}

/// A reply as a Windows buffer: hidapi hands unnumbered input reports back
/// without the report ID (32 bytes); some backends keep it (33 bytes, the
/// first zero).
pub fn normalize(reply: &[u8]) -> Result<[u8; WIRE_LEN], ReplyError> {
    let mut w = [0u8; WIRE_LEN];
    match reply.len() {
        REPORT_LEN => w[1..].copy_from_slice(reply),
        WIRE_LEN if reply[0] == 0 => w.copy_from_slice(reply),
        n => return Err(ReplyError::Length(n)),
    }
    Ok(w)
}

/// Whether `reply` answers `request`: it echoes the command and its third
/// byte (buffer offsets 1–3). Anything else on the pipe (another reply, a
/// notice) is not the answer and is skipped by the caller.
pub fn is_echo(request: &[u8; WIRE_LEN], reply: &[u8; WIRE_LEN]) -> bool {
    reply[1..4] == request[1..4]
}

/// The battery as the keyboard reported it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BatteryLevel {
    /// 1–100 %.
    Percent(u8),
    /// `00` or a value above 100: possibly a sentinel (charging, full,
    /// asleep, empty), none of which was witnessed on this receiver, so it
    /// is not guessed at (research/WIRELESS-PROTOCOL.md).
    Unresolved(u8),
}

/// Decode a reply to [`battery_request`]. The echo and checksum must hold:
/// the one witnessed reply had both, and nothing else is known to be a
/// battery reading.
pub fn parse_battery(reply: &[u8]) -> Result<BatteryLevel, ReplyError> {
    let w = normalize(reply)?;
    if !is_echo(&battery_request(), &w) {
        return Err(ReplyError::NotAnEcho(w[1], w[2], w[3]));
    }
    let want = checksum(&w);
    if w[CHECKSUM_AT] != want {
        return Err(ReplyError::Checksum { got: w[CHECKSUM_AT], want });
    }
    Ok(match w[4] {
        p @ 1..=100 => BatteryLevel::Percent(p),
        raw => BatteryLevel::Unresolved(raw),
    })
}

/// A global lighting effect in the `05 10` frame, as raw bytes. The app
/// builds it with [`lighting`], which checks the values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LightingCandidate {
    pub mode: u8,
    pub rgb: [u8; 3],
    pub rainbow: bool,
    pub brightness: u8,
    pub speed: u8,
    pub direction: u8,
}

/// The lighting frame, values unchecked (experiments; [`guard`] still checks
/// them before anything is sent).
pub fn lighting_candidate(l: &LightingCandidate) -> [u8; WIRE_LEN] {
    frame(cmd::LIGHTING, |w| {
        w[4] = l.mode;
        w[5..8].copy_from_slice(&l.rgb);
        w[12] = u8::from(l.rainbow);
        w[13] = l.brightness;
        w[14] = l.speed;
        w[15] = l.direction;
        w[18..20].copy_from_slice(&TRAILER);
    })
}

/// The lighting frame for `s`, with the ranges the wired family takes
/// (`sonix::lighting_data`): a known effect, levels 0–5, direction 0–3.
pub fn lighting(s: &crate::sonix::EffectSettings) -> Result<[u8; WIRE_LEN], crate::sonix::Invalid> {
    crate::sonix::lighting_data(s)?;
    Ok(lighting_candidate(&LightingCandidate {
        mode: s.mode,
        rgb: s.color,
        rainbow: s.rainbow,
        brightness: s.brightness,
        speed: s.speed,
        direction: s.direction,
    }))
}

/// Whether a lighting frame's values are ones the keyboard knows.
/// A one-key frame carries a real LED index and an entry the keymap encoder
/// produces (the same 4-byte entries the cable's verified keymap uses), and
/// nothing else.
fn key_values_ok(w: &[u8; WIRE_LEN]) -> bool {
    (1..=crate::sonix::keymap::KEYMAP_MAX_IDX).contains(&w[3])
        && crate::sonix::keymap::KeyAction::decode([w[4], w[5], w[6], w[7]]).is_some()
        && w[8..CHECKSUM_AT].iter().all(|&b| b == 0)
}

/// A macro page: `09 SIZE PAGE`, size at most 28, a page the largest image
/// can have. Its 28 data bytes are the image's and are not judged here.
fn is_macro_page(w: &[u8; WIRE_LEN]) -> bool {
    w[1] == cmd::MACRO[0] && w[2] <= cmd::MACRO[1]
}

fn macro_page_ok(w: &[u8; WIRE_LEN]) -> bool {
    usize::from(w[3]) <= MACRO_DATA_MAX / 28 + 1
}

/// The settings batch with values the AJAZZ app sends: the fixed bytes, 0/1
/// locks, Fn switch 0 (momentary) / 1 (toggle), sleep 0 never, 1 = 1 min,
/// 2 = 5 min, 3 = 30 min, key response level 1–5 (research/AJAZZ-SETTINGS.md),
/// the trailer and zeros elsewhere.
fn settings_values_ok(w: &[u8; WIRE_LEN]) -> bool {
    w[3] == 0
        && w[4] == 0
        && w[5] == 1
        && w[6..=9].iter().all(|&b| b <= 1)
        && w[10] <= 3
        && w[11] == 0
        && (1..=5).contains(&w[12])
        && w[13..18].iter().all(|&b| b == 0)
        && w[18..20] == TRAILER
        && w[20..CHECKSUM_AT].iter().all(|&b| b == 0)
}

/// The per-key header (vendor `0x44be90`: dword `0x80001005`): lighting
/// mode `0x80` (user colours, the cable's `MODE_PER_KEY`), brightness at
/// wire 13, nothing else but the trailer.
fn is_per_key_header(w: &[u8; WIRE_LEN]) -> bool {
    [w[1], w[2]] == cmd::LIGHTING
        && w[3] == 0
        && w[4] == crate::sonix::MODE_PER_KEY
        && w[13] <= crate::sonix::MAX_LEVEL
        && w[18..20] == TRAILER
        && w[5..13].iter().chain(&w[14..18]).chain(&w[20..CHECKSUM_AT]).all(|&b| b == 0)
}

fn lighting_values_ok(w: &[u8; WIRE_LEN]) -> bool {
    w[3] == 0
        && crate::sonix::effect(w[4]).is_some()
        && w[12] <= 1
        && w[13] <= crate::sonix::MAX_LEVEL
        && w[14] <= crate::sonix::MAX_LEVEL
        && w[15] <= 3
        && w[18..20] == TRAILER
        && w[8..12].iter().chain(&w[16..18]).chain(&w[20..CHECKSUM_AT]).all(|&b| b == 0)
}

/// A local date and time for the clock frame. Kept under its original name
/// (the `receiver_experiment` example uses it); the verified builder is
/// [`clock_candidate`], and [`guard`] checks its values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClockCandidate {
    /// 2000–2255.
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
    /// 0 = Sunday … 6 = Saturday (the source's convention; unconfirmed on
    /// the keyboard's display).
    pub weekday: u8,
}

/// The clock frame (verified 2026-12-11; it echoes `0C 10 00` and sets the
/// screen clock). `None` for a date the frame cannot hold.
pub fn clock_candidate(t: &ClockCandidate) -> Option<[u8; WIRE_LEN]> {
    let year = u8::try_from(t.year.checked_sub(2000)?).ok()?;
    let valid = (1..=12).contains(&t.month)
        && (1..=31).contains(&t.day)
        && t.hour < 24
        && t.minute < 60
        && t.second < 60
        && t.weekday < 7;
    valid.then(|| {
        frame(cmd::CLOCK, |w| {
            w[5] = 0x01;
            w[6] = 0x5A;
            w[7..13].copy_from_slice(&[year, t.month, t.day, t.hour, t.minute, t.second]);
            w[14] = t.weekday;
            w[18..20].copy_from_slice(&TRAILER);
        })
    })
}

/// A whole-layer keymap page: `10` (base) or `12` (Fn), pages 0–19 with 28
/// data bytes (`1C`) and page 20 with 16 (`10`). Nothing else.
fn keymap_page_ok(w: &[u8; WIRE_LEN]) -> bool {
    match w[3] {
        0..=19 => w[2] == cmd::KEYMAP_BASE[1],
        20 => w[2] == cmd::KEYMAP_BASE_LAST[1],
        _ => false,
    }
}

/// A per-key table page: `14`, pages 0–19 with 28 data bytes (`1C`); page
/// 20 is the last of the 576-byte table (`10`), and page 6 may be the last
/// of the 192-byte table (`18`). Nothing else.
fn per_key_page_ok(w: &[u8; WIRE_LEN]) -> bool {
    match w[3] {
        0..=19 if w[3] == 6 => w[2] == cmd::PER_KEY_TABLE[1] || w[2] == cmd::PER_KEY_TABLE_LAST_SHORT[1],
        0..=19 => w[2] == cmd::PER_KEY_TABLE[1],
        20 => w[2] == cmd::PER_KEY_TABLE_LAST_FULL[1],
        _ => false,
    }
}

/// The clock frame's values: the fixed bytes, a real date and time, the
/// weekday, the trailer and zeros elsewhere (verified 2026-12-11).
fn clock_values_ok(w: &[u8; WIRE_LEN]) -> bool {
    w[3] == 0
        && w[4] == 0
        && w[5] == 1
        && w[6] == 0x5A
        && (1..=12).contains(&w[8])
        && (1..=31).contains(&w[9])
        && w[10] < 24
        && w[11] < 60
        && w[12] < 60
        && w[13] == 0
        && w[14] < 7
        && w[15..18].iter().all(|&b| b == 0)
        && w[18..20] == TRAILER
        && w[20..CHECKSUM_AT].iter().all(|&b| b == 0)
}

/// The music frame's values: `0B 1C 00`, any `FORE BACK LEVEL`, any 21
/// column bytes, zeros after them. RAM only (verified 2026-12-11).
fn music_values_ok(w: &[u8; WIRE_LEN]) -> bool {
    w[3] == 0 && w[28..CHECKSUM_AT].iter().all(|&b| b == 0)
}

/// Why the guard kept a frame back.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Blocked {
    #[error("frame is {0} bytes; the receiver takes exactly {WIRE_LEN}")]
    Length(usize),
    #[error("report ID 0x{0:02X}; the receiver uses none (00)")]
    ReportId(u8),
    #[error("checksum byte 0x{got:02X}, expected 0x{want:02X}")]
    Checksum { got: u8, want: u8 },
    #[error("command {0:02X} {1:02X} has no hardware evidence on this receiver yet")]
    Unverified(u8, u8),
    #[error("command {0:02X} {1:02X} is not known")]
    Unknown(u8, u8),
    #[error("command {0:02X} {1:02X} carries values the keyboard does not know")]
    Values(u8, u8),
}

/// The last check before a frame reaches the receiver, whatever the caller
/// meant to send: exactly [`WIRE_LEN`] bytes, report ID 0, a correct
/// checksum, a command in [`VERIFIED`], and values the keyboard knows.
/// Unknown commands never go out.
pub fn guard(wire: &[u8]) -> Result<(), Blocked> {
    let w: &[u8; WIRE_LEN] = wire.try_into().map_err(|_| Blocked::Length(wire.len()))?;
    if w[0] != 0 {
        return Err(Blocked::ReportId(w[0]));
    }
    let want = checksum(w);
    if w[CHECKSUM_AT] != want {
        return Err(Blocked::Checksum { got: w[CHECKSUM_AT], want });
    }
    let c = [w[1], w[2]];
    let values_ok = match c {
        cmd::LIGHTING => {
            if w[4] == crate::sonix::MODE_PER_KEY {
                is_per_key_header(w)
            } else {
                lighting_values_ok(w)
            }
        }
        cmd::KEY_BASE | cmd::KEY_FN => key_values_ok(w),
        cmd::SETTINGS => settings_values_ok(w),
        cmd::CLOCK => clock_values_ok(w),
        cmd::MUSIC => music_values_ok(w),
        cmd::KEYMAP_BASE | cmd::KEYMAP_BASE_LAST | cmd::KEYMAP_FN | cmd::KEYMAP_FN_LAST => keymap_page_ok(w),
        cmd::PER_KEY_TABLE | cmd::PER_KEY_TABLE_LAST_FULL | cmd::PER_KEY_TABLE_LAST_SHORT => per_key_page_ok(w),
        _ if is_macro_page(w) => macro_page_ok(w),
        _ => true,
    };
    if !values_ok {
        Err(Blocked::Values(c[0], c[1]))
    } else if VERIFIED.contains(&c) || is_macro_page(w) {
        Ok(())
    } else {
        Err(Blocked::Unknown(c[0], c[1]))
    }
}

/// The check for a supervised hardware experiment, and nothing else: a
/// frame the plain [`guard`] refuses may pass only if it is byte for byte one
/// the user approved (`approved`) and every structural check holds. Since
/// 2026-12-11 no builder is left without evidence, so in practice only the
/// verified frames pass (and unknown commands never do). The app never calls
/// this; only the `receiver_experiment` example does, and it asks the user at
/// the keyboard to confirm the exact bytes first.
pub fn guard_approved_experiment(wire: &[u8], approved: &[[u8; WIRE_LEN]]) -> Result<(), Blocked> {
    match guard(wire) {
        Ok(()) => Ok(()),
        Err(Blocked::Unverified(a, b)) => {
            if approved.iter().any(|f| f.as_slice() == wire) {
                Ok(())
            } else {
                Err(Blocked::Unverified(a, b))
            }
        }
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The reply witnessed on the user's receiver (2026-12-10,
    /// research/ak980-receiver-observation.json), as a 33-byte buffer.
    fn witnessed_reply() -> [u8; WIRE_LEN] {
        let mut w = [0u8; WIRE_LEN];
        w[1..5].copy_from_slice(&[0x20, 0x01, 0x00, 0x5C]);
        w[32] = 0x7D;
        w
    }

    #[test]
    fn battery_request_is_the_witnessed_bytes() {
        let r = battery_request();
        assert_eq!(&r[..4], &[0x00, 0x20, 0x01, 0x00]);
        assert!(r[4..32].iter().all(|&b| b == 0));
        assert_eq!(r[32], 0x21);
        assert_eq!(guard(&r), Ok(()));
    }

    #[test]
    fn the_witnessed_reply_reads_92_percent() {
        let w = witnessed_reply();
        assert_eq!(parse_battery(&w), Ok(BatteryLevel::Percent(92)));
        // hidapi hands it back without the report ID.
        assert_eq!(parse_battery(&w[1..]), Ok(BatteryLevel::Percent(92)));
    }

    #[test]
    fn a_reply_must_echo_and_sum() {
        let mut w = witnessed_reply();
        w[2] = 0x02;
        w[32] = checksum(&w);
        assert_eq!(parse_battery(&w), Err(ReplyError::NotAnEcho(0x20, 0x02, 0x00)));
        let mut w = witnessed_reply();
        w[32] = 0x7E;
        assert_eq!(parse_battery(&w), Err(ReplyError::Checksum { got: 0x7E, want: 0x7D }));
        assert_eq!(parse_battery(&[0u8; 64]), Err(ReplyError::Length(64)));
        let mut numbered = witnessed_reply();
        numbered[0] = 5;
        assert_eq!(parse_battery(&numbered), Err(ReplyError::Length(33)));
    }

    #[test]
    fn levels_above_100_are_not_guessed() {
        let mut w = witnessed_reply();
        w[4] = 0xFF;
        w[32] = checksum(&w);
        assert_eq!(parse_battery(&w), Ok(BatteryLevel::Unresolved(0xFF)));
        w[4] = 100;
        w[32] = checksum(&w);
        assert_eq!(parse_battery(&w), Ok(BatteryLevel::Percent(100)));
        // 00 may be a sentinel, not an empty battery.
        w[4] = 0;
        w[32] = checksum(&w);
        assert_eq!(parse_battery(&w), Ok(BatteryLevel::Unresolved(0)));
        w[4] = 1;
        w[32] = checksum(&w);
        assert_eq!(parse_battery(&w), Ok(BatteryLevel::Percent(1)));
    }

    #[test]
    fn frames_have_the_source_layout() {
        let l = lighting_candidate(&LightingCandidate {
            mode: 3,
            rgb: [0x11, 0x22, 0x33],
            rainbow: true,
            brightness: 4,
            speed: 2,
            direction: 1,
        });
        assert_eq!(&l[..8], &[0x00, 0x05, 0x10, 0x00, 3, 0x11, 0x22, 0x33]);
        assert_eq!(&l[12..16], &[1, 4, 2, 1]);
        assert_eq!(&l[18..20], &[0xAA, 0x55]);
        assert_eq!(l[32], checksum(&l));

        let t = ClockCandidate { year: 2026, month: 12, day: 10, hour: 17, minute: 40, second: 51, weekday: 4 };
        let c = clock_candidate(&t).expect("valid date");
        assert_eq!(&c[..3], &[0x00, 0x0C, 0x10]);
        assert_eq!(&c[5..13], &[0x01, 0x5A, 26, 12, 10, 17, 40, 51]);
        assert_eq!(c[14], 4);
        assert_eq!(&c[18..20], &[0xAA, 0x55]);
        assert_eq!(c[32], checksum(&c));
        assert_eq!(clock_candidate(&ClockCandidate { year: 1999, ..t }), None);
        assert_eq!(clock_candidate(&ClockCandidate { year: 2256, ..t }), None);
        assert_eq!(clock_candidate(&ClockCandidate { month: 13, ..t }), None);
        assert_eq!(clock_candidate(&ClockCandidate { weekday: 7, ..t }), None);
    }

    #[test]
    fn the_guard_lets_verified_commands_out() {
        assert_eq!(guard(&battery_request()), Ok(()));
        let off = LightingCandidate { mode: 0, rgb: [0; 3], rainbow: false, brightness: 0, speed: 0, direction: 0 };
        assert_eq!(guard(&lighting_candidate(&off)), Ok(()));
        let t = ClockCandidate { year: 2026, month: 1, day: 1, hour: 0, minute: 0, second: 0, weekday: 4 };
        assert_eq!(guard(&clock_candidate(&t).unwrap()), Ok(()));

        // Unknown commands, wrong lengths, report IDs and checksums.
        let mut unknown = battery_request();
        unknown[1] = 0x7F;
        unknown[2] = 0x03;
        unknown[32] = checksum(&unknown);
        assert_eq!(guard(&unknown), Err(Blocked::Unknown(0x7F, 0x03)));
        assert_eq!(guard(&battery_request()[1..]), Err(Blocked::Length(32)));
        assert_eq!(guard(&[0u8; 65]), Err(Blocked::Length(65)));
        let mut id = battery_request();
        id[0] = 1;
        assert!(matches!(guard(&id), Err(Blocked::ReportId(1))));
        let mut sum = battery_request();
        sum[32] ^= 1;
        assert!(matches!(guard(&sum), Err(Blocked::Checksum { .. })));
    }

    #[test]
    fn the_clock_guard_checks_its_values() {
        let t = ClockCandidate { year: 2026, month: 12, day: 10, hour: 9, minute: 30, second: 0, weekday: 4 };
        let base = clock_candidate(&t).unwrap();
        let resum = |at: usize, v: u8| {
            let mut w = base;
            w[at] = v;
            w[32] = checksum(&w);
            w
        };
        for (at, v) in [
            (3, 1),
            (4, 1),
            (5, 0),
            (6, 0),
            (8, 0),
            (8, 13),
            (9, 0),
            (9, 32),
            (10, 24),
            (11, 60),
            (12, 60),
            (13, 1),
            (14, 7),
            (15, 1),
            (17, 1),
            (18, 0),
            (20, 1),
        ] {
            assert_eq!(guard(&resum(at, v)), Err(Blocked::Values(0x0C, 0x10)), "byte {at} = {v}");
        }
    }

    #[test]
    fn an_experiment_passes_only_a_valid_frame_and_nothing_unknown() {
        let t = ClockCandidate { year: 2026, month: 12, day: 10, hour: 9, minute: 30, second: 0, weekday: 4 };
        let clock = clock_candidate(&t).unwrap();
        // A verified frame needs no experiment approval, and a valid one is
        // never refused.
        assert_eq!(guard(&clock), Ok(()));
        assert_eq!(guard_approved_experiment(&clock, &[clock]), Ok(()));
        // Unknown commands and broken frames never pass, approved or not.
        let mut unknown = clock;
        unknown[1] = 0x7F;
        unknown[32] = checksum(&unknown);
        assert_eq!(guard_approved_experiment(&unknown, &[unknown]), Err(Blocked::Unknown(0x7F, 0x10)));
        let mut bad = clock;
        bad[32] ^= 1;
        assert!(guard_approved_experiment(&bad, &[bad]).is_err());
        // Structural values are checked before the approved list is looked at.
        let mut bad_values = clock;
        bad_values[8] = 13;
        bad_values[32] = checksum(&bad_values);
        assert_eq!(guard_approved_experiment(&bad_values, &[bad_values]), Err(Blocked::Values(0x0C, 0x10)));
    }

    /// The three frames of the approved test (WIRELESS-PROTOCOL.md).
    #[test]
    fn lighting_builds_the_witnessed_frames() {
        use crate::sonix::EffectSettings;
        let rainbow = EffectSettings::factory();
        let green =
            EffectSettings { mode: 1, color: [0, 0xFF, 0], rainbow: false, brightness: 5, speed: 3, direction: 0 };
        let r = lighting(&rainbow).unwrap();
        let g = lighting(&green).unwrap();
        assert_eq!(&r[..20], &[0, 5, 0x10, 0, 0x0B, 0xFF, 0, 0, 0, 0, 0, 0, 1, 5, 3, 0, 0, 0, 0xAA, 0x55]);
        assert_eq!(r[32], 0x27);
        assert_eq!(&g[..20], &[0, 5, 0x10, 0, 1, 0, 0xFF, 0, 0, 0, 0, 0, 0, 5, 3, 0, 0, 0, 0xAA, 0x55]);
        assert_eq!(g[32], 0x1C);
        assert!(r[20..32].iter().chain(&g[20..32]).all(|&b| b == 0));
        assert_eq!(guard(&r), Ok(()));
        assert_eq!(guard(&g), Ok(()));
    }

    #[test]
    fn lighting_refuses_values_the_keyboard_does_not_know() {
        use crate::sonix::EffectSettings;
        let ok = EffectSettings::factory();
        assert!(lighting(&EffectSettings { mode: 20, ..ok }).is_err());
        assert!(lighting(&EffectSettings { brightness: 6, ..ok }).is_err());
        assert!(lighting(&EffectSettings { speed: 6, ..ok }).is_err());
        assert!(lighting(&EffectSettings { direction: 4, ..ok }).is_err());
        // The guard checks the bytes themselves, whoever built them.
        let base = lighting(&ok).unwrap();
        let resum = |mut w: [u8; WIRE_LEN], at: usize, v: u8| {
            w[at] = v;
            w[CHECKSUM_AT] = checksum(&w);
            w
        };
        for (at, v) in [(3, 1), (4, 20), (12, 2), (13, 6), (14, 6), (15, 4), (18, 0), (19, 0), (9, 1), (16, 1), (25, 1)]
        {
            assert_eq!(guard(&resum(base, at, v)), Err(Blocked::Values(0x05, 0x10)), "byte {at} = {v}");
        }
    }

    #[test]
    fn verified_and_candidates_never_overlap() {
        for c in VERIFIED {
            assert!(!CANDIDATES.contains(c), "{c:02X?}");
        }
    }
}

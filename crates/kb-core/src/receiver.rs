//! Talking to the keyboard through its 2.4 GHz receiver: one request at a
//! time, bounded in time and attempts.
//!
//! The receiver stays on the USB bus while the keyboard behind it sleeps,
//! is switched off, is on the cable or out of range. A request that gets no
//! answer is therefore a link state ([`Link::Unreachable`]), not a broken
//! receiver; a write the OS cannot complete is ([`ReceiverError::Transport`],
//! and the caller drops the handle).
//!
//! Only commands in `kb_protocol::receiver::VERIFIED` (the battery read, the
//! global lighting effect, key frames and whole layers, per-key colours,
//! macros, the settings batch, the clock and music) leave: every frame goes
//! through `kb_protocol::receiver::guard` right before the write.
//!
//! Battery and radio: each request may wake the keyboard's radio. Nothing
//! here polls; the caller decides how seldom to ask, and asks nothing while
//! a game wants quiet.

use kb_protocol::receiver::{self as proto, BatteryLevel, WIRE_LEN};
use kb_transport::hid::HidChannel;
use kb_transport::TransportError;
use std::time::{Duration, Instant};

/// How long one attempt waits for its echo. The battery read witnessed on
/// the user's receiver answered within this window on its second attempt
/// (research/Inspect-Ak980.ps1).
pub const REPLY_WINDOW: Duration = Duration::from_millis(1100);

/// Sends per request: the first may only wake the keyboard (witnessed: the
/// first battery request timed out, the second was answered). Never more:
/// the read was all that was proven, and blind repeats cost battery.
pub const ATTEMPTS: u32 = 2;

/// Reports that are not the awaited echo are skipped, up to this many per
/// attempt, so a chatty pipe cannot hold the actor.
const MAX_SKIPPED: u32 = 32;

/// Between key frames: each one is a flash write, and the vendor sender
/// waits this long between them (`cmd_delaytime`). A repeat would store the
/// same entry again, so the pause is about leaving the keyboard time. Macro
/// pages use the same pause.
pub const KEY_DELAY: Duration = Duration::from_millis(35);

/// How long one macro page waits for its `09 SIZE PAGE` echo before it is
/// sent again: the vendor waits up to this for each page.
pub const MACRO_REPLY_WINDOW: Duration = Duration::from_millis(200);

#[derive(Debug, thiserror::Error)]
pub enum ReceiverError {
    /// The frame was kept back before anything was sent.
    #[error("refused before sending: {0}")]
    Blocked(#[from] proto::Blocked),
    /// No echo within [`ATTEMPTS`] × [`REPLY_WINDOW`]: the keyboard is
    /// asleep, off, on the cable or out of range.
    #[error("the keyboard did not answer through the receiver")]
    NoAnswer,
    /// An echo came but was not a valid answer (bad checksum).
    #[error("invalid reply: {0}")]
    Reply(#[from] proto::ReplyError),
    /// The settings are not ones the keyboard knows; nothing was sent.
    #[error(transparent)]
    Invalid(#[from] kb_protocol::sonix::Invalid),
    /// A macro page got no echo twice: the upload stopped, and the keyboard
    /// may have committed a prefix of the new macro image.
    #[error(
        "macro upload interrupted; the keyboard keeps its previous macros only if the last page never arrived — try again"
    )]
    MacroInterrupted,
    /// A whole-layer keymap page got no echo twice: the keyboard's layout may
    /// be partly updated.
    #[error("keymap upload interrupted; the keyboard's layout may be partly updated — try again")]
    KeymapInterrupted,
    /// A per-key colour page got no echo twice: the keyboard's colours may be
    /// partly updated.
    #[error("per-key upload interrupted; the keyboard's colours may be partly updated — try again")]
    PerKeyInterrupted,
    /// The receiver's channel itself failed (unplugged, a write that timed
    /// out): drop the handle and open it again later.
    #[error(transparent)]
    Transport(#[from] TransportError),
}

impl ReceiverError {
    /// The handle must go (hidapi reuses a timed-out write's OVERLAPPED).
    pub fn needs_reopen(&self) -> bool {
        matches!(self, Self::Transport(_))
    }
}

pub type Result<T> = std::result::Result<T, ReceiverError>;

/// A key write that stopped before every frame was confirmed: `confirmed`
/// frames were stored (the keyboard echoed them), then `error` stopped the
/// rest. The caller can record exactly what the keyboard took.
#[derive(Debug, thiserror::Error)]
#[error("{error} (after {confirmed} key(s) were confirmed)")]
pub struct KeyWriteError {
    pub confirmed: usize,
    #[source]
    pub error: ReceiverError,
}

/// The receiver's command collection: 33-byte output out, input in.
/// Implemented by the HID channel and by test fakes.
pub trait ShortPort {
    /// Write one output report (report ID first, exactly [`WIRE_LEN`]).
    fn write(&mut self, wire: &[u8; WIRE_LEN]) -> Result<()>;
    /// Wait up to `timeout` for one input report; `None` when none came.
    fn read(&mut self, timeout: Duration) -> Result<Option<Vec<u8>>>;
}

impl ShortPort for HidChannel {
    fn write(&mut self, wire: &[u8; WIRE_LEN]) -> Result<()> {
        self.write_output(wire)?;
        Ok(())
    }
    fn read(&mut self, timeout: Duration) -> Result<Option<Vec<u8>>> {
        let ms = timeout.as_millis().clamp(0, i32::MAX as u128) as i32;
        match self.read_input(WIRE_LEN, ms) {
            Ok(r) => Ok(Some(r)),
            Err(TransportError::Timeout(_)) => Ok(None),
            Err(e) => Err(e.into()),
        }
    }
}

/// What the app knows about the keyboard behind the receiver.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Link {
    /// Nothing asked yet.
    #[default]
    Unknown,
    /// The last request was answered.
    Reachable,
    /// The last request got no answer.
    Unreachable,
}

/// Counters for the diagnostics page.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Stats {
    pub requests: u64,
    pub sends: u64,
    pub answered: u64,
    pub no_answer: u64,
    /// Input reports that were not the awaited echo.
    pub skipped: u64,
}

/// A request/reply session on the receiver's command collection.
pub struct Receiver<P: ShortPort = HidChannel> {
    port: P,
    link: Link,
    stats: Stats,
    window: Duration,
    /// Pause between key frames ([`KEY_DELAY`]); zeroed in tests.
    delay: Duration,
    /// How long one macro page waits for its echo ([`MACRO_REPLY_WINDOW`]).
    page_window: Duration,
}

impl<P: ShortPort> Receiver<P> {
    pub fn new(port: P) -> Self {
        Self {
            port,
            link: Link::Unknown,
            stats: Stats::default(),
            window: REPLY_WINDOW,
            delay: KEY_DELAY,
            page_window: MACRO_REPLY_WINDOW,
        }
    }

    /// A shorter reply window, for tests.
    #[cfg(test)]
    fn with_window(mut self, window: Duration) -> Self {
        self.window = window;
        self.delay = Duration::ZERO;
        self.page_window = Duration::from_millis(5);
        self
    }

    pub fn link(&self) -> Link {
        self.link
    }

    pub fn stats(&self) -> Stats {
        self.stats
    }

    /// Ask the battery level. Read-only on the keyboard.
    pub fn battery(&mut self) -> Result<BatteryLevel> {
        let reply = self.transact(&proto::battery_request())?;
        Ok(proto::parse_battery(&reply)?)
    }

    /// Store a global lighting effect on the keyboard (`05 10`; flash, it
    /// survives a power cycle).
    ///
    /// The keyboard is asked its battery first: only the keyboard answers
    /// that (a sleeping or absent keyboard leaves it unanswered, witnessed),
    /// so it wakes the radio and proves the keyboard is there before the
    /// frame goes. Whether the `05 10` echo comes from the keyboard or from
    /// the receiver itself is not known; without this check a frame could be
    /// "acknowledged" while the keyboard slept. No answer: nothing is sent.
    /// The frame is then sent like any request (a repeat that lands twice
    /// stores the same effect).
    pub fn apply_effect(&mut self, settings: &kb_protocol::sonix::EffectSettings) -> Result<[u8; WIRE_LEN]> {
        let frame = proto::lighting(settings)?;
        self.battery()?;
        self.transact(&frame)?;
        Ok(frame)
    }

    /// Store the keyboard's options (`07 10`: Fn switch, sleep time, key
    /// response level and the three shortcut locks) on the keyboard behind
    /// the receiver. One frame is one stored (flash) write: all six values
    /// go together and cannot be read back.
    ///
    /// Like [`Self::apply_effect`], the battery is read first: only the
    /// keyboard answers it, so it wakes the radio and proves the keyboard is
    /// there before the frame goes. No answer: nothing is sent. The frame is
    /// then checked by [`proto::guard`] (values in the ranges the keyboard
    /// knows) and sent like any request, waiting for its echo.
    pub fn apply_settings(&mut self, frame: &[u8; WIRE_LEN]) -> Result<[u8; WIRE_LEN]> {
        proto::guard(frame)?;
        self.battery()?;
        self.transact(frame)?;
        Ok(*frame)
    }

    /// Store one remapped key per frame, in order.
    ///
    /// Like [`Self::apply_effect`], the battery is read first: only the
    /// keyboard answers it, so it wakes the radio and proves the keyboard is
    /// there before any frame goes. No answer: nothing is sent. Each frame
    /// then goes through [`Self::transact`], which runs [`proto::guard`] and
    /// waits for the echo, with [`KEY_DELAY`] between frames. At the first
    /// failure it stops and reports how many frames were confirmed, so the
    /// caller can record exactly what the keyboard took.
    pub fn apply_keys(&mut self, frames: &[[u8; WIRE_LEN]]) -> std::result::Result<usize, KeyWriteError> {
        self.battery().map_err(|error| KeyWriteError { confirmed: 0, error })?;
        for (i, frame) in frames.iter().enumerate() {
            if i > 0 && !self.delay.is_zero() {
                std::thread::sleep(self.delay);
            }
            self.transact(frame).map_err(|error| KeyWriteError { confirmed: i, error })?;
        }
        Ok(frames.len())
    }

    /// Upload the macro image pages `frames` (`09 SIZE PAGE`,
    /// [`kb_protocol::receiver::macro_frames`]), in order.
    ///
    /// As with [`Self::apply_keys`], the battery is read first: only the
    /// keyboard answers it, so it wakes the radio and proves the keyboard is
    /// there. No answer: nothing is sent. Each page then goes through
    /// [`proto::guard`] and waits up to [`MACRO_REPLY_WINDOW`] for its own
    /// echo; a page with no echo is sent once more, and if it is still silent
    /// the upload stops with [`ReceiverError::MacroInterrupted`]. A page
    /// sequence without its final `AA 55` page is not committed by the
    /// keyboard, but the error says so rather than claiming the macros were
    /// kept. [`KEY_DELAY`] separates the pages.
    pub fn apply_macro_pages(&mut self, frames: &[[u8; WIRE_LEN]]) -> Result<()> {
        self.battery()?;
        for (i, frame) in frames.iter().enumerate() {
            if i > 0 && !self.delay.is_zero() {
                std::thread::sleep(self.delay);
            }
            match self.page_transact(frame) {
                Ok(_) => {}
                Err(ReceiverError::NoAnswer) => match self.page_transact(frame) {
                    Ok(_) => {}
                    Err(ReceiverError::NoAnswer) => {
                        self.link = Link::Unreachable;
                        self.stats.no_answer += 1;
                        return Err(ReceiverError::MacroInterrupted);
                    }
                    Err(e) => return Err(e),
                },
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    /// Send one whole keymap layer (`10`/`12` pages,
    /// [`kb_protocol::receiver::keymap_frames`]) as one stored write.
    ///
    /// As with [`Self::apply_macro_pages`], the battery is read first; every
    /// page must be confirmed, a silent page is sent once more, and a page
    /// still silent stops the upload with [`ReceiverError::KeymapInterrupted`]
    /// (the caller leaves its record unchanged and says the layout may be
    /// partly updated). [`KEY_DELAY`] separates the pages.
    pub fn apply_keymap_pages(&mut self, frames: &[[u8; WIRE_LEN]]) -> Result<()> {
        self.apply_pages(frames, || ReceiverError::KeymapInterrupted)
    }

    /// Send per-key colour pages (the `05 10 00 80` header and `14` pages,
    /// [`kb_protocol::receiver::per_key_frames`]) as one stored write, with
    /// the same confirmation as [`Self::apply_keymap_pages`]
    /// ([`ReceiverError::PerKeyInterrupted`] on a silent page twice).
    pub fn apply_per_key_pages(&mut self, frames: &[[u8; WIRE_LEN]]) -> Result<()> {
        self.apply_pages(frames, || ReceiverError::PerKeyInterrupted)
    }

    /// Send the clock frame (`0C 10`, [`proto::clock_candidate`]) as one
    /// stored write. The battery is read first, as for an effect; then the
    /// frame waits for its echo like any request.
    pub fn apply_clock(&mut self, frame: &[u8; WIRE_LEN]) -> Result<[u8; WIRE_LEN]> {
        self.battery()?;
        self.transact(frame)?;
        Ok(*frame)
    }

    /// Stream one music / live lighting frame (`0B 1C`,
    /// [`proto::music_frame`]). RAM only: no battery read, no flash write,
    /// and no echo awaited (the stream is a frame at a time). Any input
    /// already waiting is drained so a stream cannot leave a backlog.
    pub fn stream_music(&mut self, frame: &[u8; WIRE_LEN]) -> Result<()> {
        proto::guard(frame)?;
        self.stats.requests += 1;
        for _ in 0..MAX_SKIPPED {
            if self.port.read(Duration::ZERO)?.is_none() {
                break;
            }
            self.stats.skipped += 1;
        }
        self.port.write(frame)?;
        self.stats.sends += 1;
        Ok(())
    }

    /// The page-by-page upload shared by the keymap and per-key sequences.
    /// `interrupted` makes the error for a page that stayed silent twice.
    fn apply_pages(&mut self, frames: &[[u8; WIRE_LEN]], interrupted: fn() -> ReceiverError) -> Result<()> {
        self.battery()?;
        for (i, frame) in frames.iter().enumerate() {
            if i > 0 && !self.delay.is_zero() {
                std::thread::sleep(self.delay);
            }
            match self.page_transact(frame) {
                Ok(_) => {}
                Err(ReceiverError::NoAnswer) => match self.page_transact(frame) {
                    Ok(_) => {}
                    Err(ReceiverError::NoAnswer) => {
                        self.link = Link::Unreachable;
                        self.stats.no_answer += 1;
                        return Err(interrupted());
                    }
                    Err(e) => return Err(e),
                },
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    /// Send one page and wait [`Self::page_window`] for its echo. One send
    /// only: the pager above decides on the retry.
    fn page_transact(&mut self, request: &[u8; WIRE_LEN]) -> Result<[u8; WIRE_LEN]> {
        proto::guard(request)?;
        self.stats.requests += 1;
        // Old input (an answer that came too late) is not this page's.
        for _ in 0..MAX_SKIPPED {
            if self.port.read(Duration::ZERO)?.is_none() {
                break;
            }
            self.stats.skipped += 1;
        }
        self.port.write(request)?;
        self.stats.sends += 1;
        let deadline = Instant::now() + self.page_window;
        let mut skipped = 0;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() || skipped >= MAX_SKIPPED {
                break;
            }
            let Some(raw) = self.port.read(left)? else { break };
            match proto::normalize(&raw) {
                Ok(w) if proto::is_echo(request, &w) => {
                    self.link = Link::Reachable;
                    self.stats.answered += 1;
                    return Ok(w);
                }
                _ => {
                    skipped += 1;
                    self.stats.skipped += 1;
                }
            }
        }
        Err(ReceiverError::NoAnswer)
    }

    /// Send `request` and wait for its echo: at most [`ATTEMPTS`] sends,
    /// each waiting [`REPLY_WINDOW`]; replies to anything else are skipped.
    fn transact(&mut self, request: &[u8; WIRE_LEN]) -> Result<[u8; WIRE_LEN]> {
        proto::guard(request)?;
        self.stats.requests += 1;
        // Old input (an answer that came too late) is not this request's.
        // Bounded: a pipe that never stops talking cannot hold the actor.
        for _ in 0..MAX_SKIPPED {
            if self.port.read(Duration::ZERO)?.is_none() {
                break;
            }
            self.stats.skipped += 1;
        }
        for _ in 0..ATTEMPTS {
            self.port.write(request)?;
            self.stats.sends += 1;
            let deadline = Instant::now() + self.window;
            let mut skipped = 0;
            loop {
                let left = deadline.saturating_duration_since(Instant::now());
                if left.is_zero() || skipped >= MAX_SKIPPED {
                    break;
                }
                let Some(raw) = self.port.read(left)? else { break };
                match proto::normalize(&raw) {
                    Ok(w) if proto::is_echo(request, &w) => {
                        self.link = Link::Reachable;
                        self.stats.answered += 1;
                        return Ok(w);
                    }
                    _ => {
                        skipped += 1;
                        self.stats.skipped += 1;
                    }
                }
            }
        }
        self.link = Link::Unreachable;
        self.stats.no_answer += 1;
        Err(ReceiverError::NoAnswer)
    }
}

/// Open the receiver's command collection only if its report layout is the
/// one witnessed (`crate::shape::is_receiver_command_shape`), and cap its
/// writes at exactly that report.
pub fn open_channel(hid: &kb_transport::hid::Hid, iface: &kb_transport::hid::HidInterface) -> Result<HidChannel> {
    let mut channel = hid.open(iface)?;
    let desc = channel.report_descriptor()?;
    if !crate::shape::is_receiver_command_shape(&desc) {
        tracing::warn!(shape = ?crate::shape::report_shape(&desc), "receiver collection has another layout; not used");
        return Err(ReceiverError::Transport(TransportError::Refused("unexpected receiver report layout")));
    }
    channel.set_output_limit(WIRE_LEN)?;
    Ok(channel)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    /// A receiver whose keyboard answers the `n`-th write onward, with
    /// optional noise before the echo.
    #[derive(Default)]
    struct Fake {
        writes: Vec<[u8; WIRE_LEN]>,
        /// Writes left unanswered first (a sleeping keyboard).
        asleep_for: usize,
        /// No answer from this write on (1-based), after the ones before.
        mute_from: Option<usize>,
        /// This one write gets no answer unless `mute_from` already covers it.
        mute_at: Option<usize>,
        /// Answer without the report ID (as hidapi on Windows does).
        strip_id: bool,
        /// Reports queued before each answer.
        noise: Vec<Vec<u8>>,
        /// Reports already waiting before the request.
        stale: VecDeque<Vec<u8>>,
        inbox: VecDeque<Vec<u8>>,
        level: u8,
        unplugged: bool,
    }

    impl ShortPort for Fake {
        fn write(&mut self, wire: &[u8; WIRE_LEN]) -> Result<()> {
            if self.unplugged {
                return Err(TransportError::Timeout(1000).into());
            }
            self.writes.push(*wire);
            let muted =
                self.mute_from.is_some_and(|from| self.writes.len() >= from) || self.mute_at == Some(self.writes.len());
            if self.writes.len() > self.asleep_for && !muted {
                self.inbox.extend(self.noise.iter().cloned());
                let mut r = *wire;
                r[4] = self.level;
                r[32] = proto::checksum(&r);
                self.inbox.push_back(if self.strip_id { r[1..].to_vec() } else { r.to_vec() });
            }
            Ok(())
        }
        fn read(&mut self, _timeout: Duration) -> Result<Option<Vec<u8>>> {
            Ok(self.stale.pop_front().or_else(|| self.inbox.pop_front()))
        }
    }

    fn rx(f: Fake) -> Receiver<Fake> {
        Receiver::new(f).with_window(Duration::from_millis(5))
    }

    #[test]
    fn an_awake_keyboard_answers_the_first_send() {
        let mut r = rx(Fake { level: 92, strip_id: true, ..Fake::default() });
        assert_eq!(r.battery().unwrap(), BatteryLevel::Percent(92));
        assert_eq!(r.port.writes.len(), 1);
        assert_eq!(r.port.writes[0], proto::battery_request());
        assert_eq!(r.link(), Link::Reachable);
    }

    #[test]
    fn a_sleeping_keyboard_gets_one_more_send_and_no_more() {
        // As witnessed: the first request timed out, the second answered.
        let mut r = rx(Fake { level: 92, asleep_for: 1, ..Fake::default() });
        assert_eq!(r.battery().unwrap(), BatteryLevel::Percent(92));
        assert_eq!(r.port.writes.len(), 2);

        let mut r = rx(Fake { level: 92, asleep_for: usize::MAX, ..Fake::default() });
        assert!(matches!(r.battery(), Err(ReceiverError::NoAnswer)));
        assert_eq!(r.port.writes.len(), ATTEMPTS as usize, "never more than two sends");
        assert_eq!(r.link(), Link::Unreachable);
        assert!(!ReceiverError::NoAnswer.needs_reopen(), "a silent keyboard is a link state");
    }

    #[test]
    fn other_reports_and_stale_answers_are_skipped() {
        let mut other = vec![0u8; WIRE_LEN];
        other[1] = 0x05;
        let mut r = rx(Fake {
            level: 40,
            noise: vec![other.clone(), vec![1, 2, 3]],
            stale: VecDeque::from([other]),
            ..Fake::default()
        });
        assert_eq!(r.battery().unwrap(), BatteryLevel::Percent(40));
        assert_eq!(r.stats().skipped, 3);
    }

    #[test]
    fn a_reply_with_its_report_id_kept_is_taken_too() {
        let mut r = rx(Fake { level: 55, strip_id: false, ..Fake::default() });
        assert_eq!(r.battery().unwrap(), BatteryLevel::Percent(55));
    }

    #[test]
    fn a_pipe_that_never_stops_does_not_hold_the_actor() {
        let noise = vec![0u8; WIRE_LEN];
        let mut r = rx(Fake { level: 10, asleep_for: usize::MAX, ..Fake::default() });
        r.port.stale = std::iter::repeat_n(noise, 10_000).collect();
        assert!(matches!(r.battery(), Err(ReceiverError::NoAnswer)));
        assert!(r.stats().skipped <= u64::from(MAX_SKIPPED) * u64::from(ATTEMPTS + 1));
        assert!(r.port.stale.len() > 9_000, "the drain stopped early");
    }

    #[test]
    fn an_unplugged_receiver_asks_for_a_reopen() {
        let mut r = rx(Fake { unplugged: true, ..Fake::default() });
        let e = r.battery().unwrap_err();
        assert!(e.needs_reopen());
    }

    /// Needs the owner's receiver plugged in (run with `--ignored`). Reads
    /// the descriptors Windows keeps; nothing is sent to the receiver.
    #[test]
    #[ignore = "needs the AK980 PRO 2.4G receiver"]
    fn hardware_the_owners_receiver_is_classified() {
        let hid = kb_transport::hid::Hid::new().expect("HID");
        let list = hid.interfaces();
        let found = crate::classify(&list, &[], |i| hid.report_descriptor_at(&i.path).ok());
        let rx = found
            .keyboards
            .iter()
            .find(|k| k.connection == kb_devices::ConnectionKind::Dongle)
            .expect("no AK980 PRO receiver detected");
        let cmd = rx.command.as_ref().expect("no command channel chosen");
        println!("receiver product {:?}, command channel interface {}", rx.product, cmd.interface_number);
        assert_eq!(cmd.interface_number, 3, "the witnessed MI_03");
        assert_eq!(rx.units(), 1);
        assert_eq!(
            rx.capabilities(),
            vec![
                kb_devices::Capability::Lighting,
                kb_devices::Capability::PerKeyRgb,
                kb_devices::Capability::Clock,
                kb_devices::Capability::Battery,
                kb_devices::Capability::Keymap,
                kb_devices::Capability::Macros,
                kb_devices::Capability::Settings
            ]
        );
    }

    /// Needs the owner's receiver plugged in and the keyboard on in 2.4 GHz
    /// mode (run with `--ignored`). Sends the battery read only (`20 01`,
    /// witnessed read-only): at most two requests.
    #[test]
    #[ignore = "needs the AK980 PRO 2.4G receiver and the keyboard awake"]
    fn hardware_the_owners_keyboard_reports_its_battery() {
        let hid = kb_transport::hid::Hid::new().expect("HID");
        let list = hid.interfaces();
        let found = crate::classify(&list, &[], |i| hid.report_descriptor_at(&i.path).ok());
        let rx = found.keyboards.iter().find(|k| k.connection == kb_devices::ConnectionKind::Dongle).expect("receiver");
        let iface = rx.command.as_ref().expect("command channel");
        let mut r = Receiver::new(open_channel(&hid, iface).expect("open"));
        let started = Instant::now();
        let level = r.battery();
        println!("battery {level:?} after {:?}; {:?}", started.elapsed(), r.stats());
        assert!(matches!(level, Ok(BatteryLevel::Percent(_))), "{level:?}");
    }

    #[test]
    fn nothing_unknown_is_ever_written() {
        let mut r = rx(Fake::default());
        let mut unknown = proto::battery_request();
        unknown[1] = 0x7F;
        unknown[2] = 0x03;
        unknown[32] = proto::checksum(&unknown);
        assert!(matches!(r.transact(&unknown), Err(ReceiverError::Blocked(_))));
        assert!(r.port.writes.is_empty());
    }

    #[test]
    fn settings_go_after_the_battery_read_and_are_echoed() {
        let mut r = rx(Fake { level: 92, ..Fake::default() });
        let frame = proto::settings_frame(1, 2, 3, [true, false, true]);
        assert_eq!(r.apply_settings(&frame).unwrap(), frame);
        // The battery first, then the one settings frame; both answered.
        assert_eq!(r.port.writes.len(), 2);
        assert_eq!(r.port.writes[0], proto::battery_request());
        assert_eq!(r.port.writes[1], frame);
        assert_eq!(r.link(), Link::Reachable);
    }

    #[test]
    fn settings_for_a_sleeping_keyboard_are_not_sent() {
        let mut r = rx(Fake { asleep_for: usize::MAX, ..Fake::default() });
        let frame = proto::settings_frame(0, 0, 1, [false; 3]);
        assert!(matches!(r.apply_settings(&frame), Err(ReceiverError::NoAnswer)));
        assert_eq!(r.port.writes.len(), ATTEMPTS as usize, "only the battery read was tried");
        assert_eq!(r.link(), Link::Unreachable);
    }

    #[test]
    fn settings_out_of_range_are_blocked_before_anything_is_sent() {
        let mut r = rx(Fake::default());
        let frame = proto::settings_frame(2, 2, 3, [false; 3]);
        assert!(matches!(r.apply_settings(&frame), Err(ReceiverError::Blocked(_))));
        assert!(r.port.writes.is_empty(), "not even the battery was read");
    }

    #[test]
    fn an_effect_is_sent_once_and_confirmed_by_its_echo() {
        use kb_protocol::sonix::EffectSettings;
        let mut r = rx(Fake { level: 0, ..Fake::default() });
        let green =
            EffectSettings { mode: 1, color: [0, 0xFF, 0], rainbow: false, brightness: 5, speed: 3, direction: 0 };
        let sent = r.apply_effect(&green).unwrap();
        // The keyboard is asked first; then the frame goes once.
        assert_eq!(r.port.writes.len(), 2);
        assert_eq!(r.port.writes[0], proto::battery_request());
        assert_eq!(r.port.writes[1], proto::lighting(&green).unwrap());
        assert_eq!(sent, r.port.writes[1]);
        assert_eq!(r.link(), Link::Reachable);
    }

    #[test]
    fn an_effect_to_a_sleeping_keyboard_is_tried_twice_then_given_up() {
        use kb_protocol::sonix::EffectSettings;
        // The first battery request only wakes it; then the frame goes.
        let mut r = rx(Fake { asleep_for: 1, level: 50, ..Fake::default() });
        r.apply_effect(&EffectSettings::factory()).unwrap();
        assert_eq!(r.port.writes.len(), 3);
        assert_eq!(r.port.writes[2], proto::lighting(&EffectSettings::factory()).unwrap());
        // A keyboard that never answers gets no lighting frame at all.
        let mut r = rx(Fake { asleep_for: 9, ..Fake::default() });
        assert!(matches!(r.apply_effect(&EffectSettings::factory()), Err(ReceiverError::NoAnswer)));
        assert_eq!(r.port.writes, vec![proto::battery_request(); 2]);
        assert_eq!(r.link(), Link::Unreachable);
    }

    #[test]
    fn an_invalid_effect_sends_nothing() {
        use kb_protocol::sonix::EffectSettings;
        let mut r = rx(Fake::default());
        let bad = EffectSettings { brightness: 9, ..EffectSettings::factory() };
        assert!(matches!(r.apply_effect(&bad), Err(ReceiverError::Invalid(_))));
        assert!(r.port.writes.is_empty());
    }

    fn base_key(index: u8, code: u8) -> [u8; WIRE_LEN] {
        use kb_protocol::sonix::keymap::{KeyAction, Layer};
        proto::key_frame(Layer::Base, index, KeyAction::key(code)).unwrap()
    }

    #[test]
    fn keys_are_stored_in_order_after_a_battery_read() {
        let mut r = rx(Fake { level: 50, ..Fake::default() });
        let frames = [base_key(1, 0x04), base_key(2, 0x05)];
        assert_eq!(r.apply_keys(&frames).unwrap(), 2);
        assert_eq!(r.port.writes.len(), 3);
        assert_eq!(r.port.writes[0], proto::battery_request());
        assert_eq!(&r.port.writes[1..], &frames);
        assert_eq!(r.link(), Link::Reachable);
    }

    #[test]
    fn no_keys_asks_the_battery_only() {
        let mut r = rx(Fake { level: 50, ..Fake::default() });
        assert_eq!(r.apply_keys(&[]).unwrap(), 0);
        assert_eq!(r.port.writes, vec![proto::battery_request()]);
    }

    #[test]
    fn keys_to_a_sleeping_keyboard_send_nothing() {
        let mut r = rx(Fake { asleep_for: usize::MAX, ..Fake::default() });
        let e = r.apply_keys(&[base_key(1, 0x04)]).unwrap_err();
        assert_eq!(e.confirmed, 0);
        assert!(matches!(e.error, ReceiverError::NoAnswer));
        assert_eq!(r.port.writes, vec![proto::battery_request(); ATTEMPTS as usize]);
        assert_eq!(r.link(), Link::Unreachable);
    }

    #[test]
    fn keys_stop_at_the_first_failure_with_an_exact_count() {
        // The battery answers, the first key answers, the second does not.
        let mut r = rx(Fake { level: 50, mute_from: Some(3), ..Fake::default() });
        let frames = [base_key(1, 0x04), base_key(2, 0x05), base_key(3, 0x06)];
        let e = r.apply_keys(&frames).unwrap_err();
        assert_eq!(e.confirmed, 1);
        assert!(matches!(e.error, ReceiverError::NoAnswer));
        // battery + key one + key two tried ATTEMPTS times.
        assert_eq!(r.port.writes.len(), 1 + 1 + ATTEMPTS as usize);
        assert_eq!(&r.port.writes[2..], &[frames[1], frames[1]][..], "the rest is never sent");
    }

    #[test]
    fn unknown_frames_never_go_out_even_after_the_battery_read() {
        // An unknown opcode is refused by the guard whatever the caller meant
        // (the app never builds one).
        let mut unknown = proto::battery_request();
        unknown[1] = 0x7F;
        unknown[2] = 0x03;
        unknown[32] = proto::checksum(&unknown);
        let mut r = rx(Fake { level: 50, ..Fake::default() });
        let e = r.apply_keys(&[unknown]).unwrap_err();
        assert_eq!(e.confirmed, 0);
        assert!(matches!(e.error, ReceiverError::Blocked(_)));
        assert_eq!(r.port.writes, vec![proto::battery_request()], "the guard kept it back");
    }

    #[test]
    fn the_clock_goes_after_the_battery_read_and_is_echoed() {
        let t = proto::ClockCandidate { year: 2026, month: 12, day: 10, hour: 9, minute: 0, second: 0, weekday: 4 };
        let frame = proto::clock_candidate(&t).unwrap();
        let mut r = rx(Fake { level: 50, ..Fake::default() });
        assert_eq!(r.apply_clock(&frame).unwrap(), frame);
        assert_eq!(r.port.writes.len(), 2);
        assert_eq!(r.port.writes[0], proto::battery_request());
        assert_eq!(r.port.writes[1], frame);
        assert_eq!(r.link(), Link::Reachable);
    }

    fn keymap_pages() -> Vec<[u8; WIRE_LEN]> {
        use kb_protocol::sonix::keymap::{keymap_table, KeyAction, Layer};
        let table = keymap_table([(1, KeyAction::key(0x04))]).unwrap();
        proto::keymap_frames(Layer::Base, &table)
    }

    fn per_key_pages() -> Vec<[u8; WIRE_LEN]> {
        let mut table = [0u8; 576];
        table[574..].copy_from_slice(&[0xAA, 0x55]);
        proto::per_key_frames(5, &table).unwrap()
    }

    #[test]
    fn a_whole_keymap_layer_goes_in_order_after_the_battery_and_is_confirmed() {
        let mut r = rx(Fake { level: 50, ..Fake::default() });
        let pages = keymap_pages();
        assert_eq!(pages.len(), 21);
        assert!(r.apply_keymap_pages(&pages).is_ok());
        assert_eq!(r.port.writes[0], proto::battery_request());
        assert_eq!(&r.port.writes[1..], &pages[..], "each page once, in order");
        assert_eq!(r.link(), Link::Reachable);
    }

    #[test]
    fn a_keymap_page_silent_twice_stops_and_says_so() {
        // The battery (1) answers; the first page (2) and its retry (3) do not.
        let mut r = rx(Fake { level: 50, mute_from: Some(2), ..Fake::default() });
        let pages = keymap_pages();
        let e = r.apply_keymap_pages(&pages).unwrap_err();
        assert!(matches!(e, ReceiverError::KeymapInterrupted));
        assert!(e.to_string().starts_with("keymap upload interrupted"), "{e}");
        assert_eq!(r.port.writes.len(), 3, "battery + the first page twice");
        assert_eq!(r.link(), Link::Unreachable);
    }

    #[test]
    fn per_key_pages_go_after_the_battery_and_are_confirmed() {
        let mut r = rx(Fake { level: 50, ..Fake::default() });
        let pages = per_key_pages();
        assert_eq!(pages.len(), 22, "header + 21 pages");
        assert!(r.apply_per_key_pages(&pages).is_ok());
        assert_eq!(r.port.writes[0], proto::battery_request());
        assert_eq!(&r.port.writes[1..], &pages[..]);
    }

    #[test]
    fn a_per_key_page_silent_twice_stops_and_says_so() {
        let mut r = rx(Fake { level: 50, mute_at: Some(2), ..Fake::default() });
        let pages = per_key_pages();
        // Page one is missed once, then answered: the whole upload succeeds.
        assert!(r.apply_per_key_pages(&pages).is_ok());
        let mut r = rx(Fake { level: 50, mute_from: Some(2), ..Fake::default() });
        let e = r.apply_per_key_pages(&pages).unwrap_err();
        assert!(matches!(e, ReceiverError::PerKeyInterrupted));
        assert!(e.to_string().starts_with("per-key upload interrupted"), "{e}");
    }

    #[test]
    fn a_music_frame_is_written_once_and_needs_no_echo_or_battery() {
        let columns: [u8; 21] = [40; 21];
        let frame = proto::music_frame(4, 0, 100, &columns);
        let mut r = rx(Fake { level: 50, ..Fake::default() });
        assert!(r.stream_music(&frame).is_ok());
        // One write only: no battery read and no reply waited for.
        assert_eq!(r.port.writes, vec![frame]);
        assert_eq!(r.stats().sends, 1);
        assert_eq!(r.stats().requests, 1);
    }

    fn macro_pages() -> Vec<[u8; WIRE_LEN]> {
        use kb_protocol::sonix::macros::{macro_data, MacroStep, StepKind};
        let data =
            macro_data(&[vec![MacroStep::new(StepKind::KeyDown, 0x04, 20), MacroStep::new(StepKind::KeyUp, 0x04, 20)]])
                .unwrap();
        proto::macro_frames(&data).unwrap()
    }

    #[test]
    fn macro_pages_go_in_order_after_a_battery_read_and_are_confirmed() {
        let mut r = rx(Fake { level: 50, ..Fake::default() });
        let pages = macro_pages();
        assert!(pages.len() > 1);
        assert!(r.apply_macro_pages(&pages).is_ok());
        assert_eq!(r.port.writes[0], proto::battery_request());
        assert_eq!(&r.port.writes[1..], &pages[..], "each page once, in order");
        assert_eq!(r.link(), Link::Reachable);
    }

    #[test]
    fn a_macro_page_without_its_echo_is_sent_again_once() {
        // The battery answers, the first page is missed once, the rest answer.
        let mut r = rx(Fake { level: 50, mute_at: Some(2), ..Fake::default() });
        let pages = macro_pages();
        assert!(r.apply_macro_pages(&pages).is_ok());
        // battery, page one twice, then the remaining pages once each.
        assert_eq!(r.port.writes.len(), 2 + pages.len());
        assert_eq!(&r.port.writes[1..3], &[pages[0], pages[0]][..]);
        assert_eq!(&r.port.writes[3..], &pages[1..]);
        assert_eq!(r.link(), Link::Reachable);
    }

    #[test]
    fn a_macro_page_silent_twice_stops_the_upload() {
        // The battery answers; from the first page on nothing does, so it is
        // sent exactly twice and the rest never goes.
        let mut r = rx(Fake { level: 50, mute_from: Some(2), ..Fake::default() });
        let pages = macro_pages();
        let e = r.apply_macro_pages(&pages).unwrap_err();
        assert!(matches!(e, ReceiverError::MacroInterrupted));
        assert!(e.to_string().starts_with("macro upload interrupted"), "{e}");
        assert_eq!(r.port.writes.len(), 3, "battery + the first page twice");
        assert_eq!(&r.port.writes[1..], &[pages[0], pages[0]][..]);
        assert_eq!(r.link(), Link::Unreachable);
    }

    #[test]
    fn macros_to_a_sleeping_keyboard_send_nothing() {
        let mut r = rx(Fake { asleep_for: usize::MAX, ..Fake::default() });
        let e = r.apply_macro_pages(&macro_pages()).unwrap_err();
        assert!(matches!(e, ReceiverError::NoAnswer));
        assert_eq!(r.port.writes, vec![proto::battery_request(); ATTEMPTS as usize]);
    }
}

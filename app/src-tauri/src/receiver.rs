//! The keyboard behind its 2.4 GHz receiver, as the device actor keeps it.
//!
//! The battery is read now and then, and a global lighting effect is stored
//! when the user (or a per-app profile) asks: the two commands witnessed on
//! the owner's receiver (`kb_core::receiver`). When to read is decided here:
//!
//! * Seldom: each request may wake the keyboard's radio and spend its
//!   battery, so the level is read [`SETTLE`] after the receiver appears,
//!   then every [`REFRESH`]; after a request nobody answered (the keyboard
//!   sleeps, is off or out of range) only every [`AFTER_NO_ANSWER`].
//! * Never while a game wants the keyboard left alone, while live lights
//!   stream to a keyboard on the cable, or while the keyboard itself is on
//!   the cable (then the receiver cannot reach it: it is in wired mode).
//!   A read that falls due then waits; it does not pile up.
//! * Never with two receivers of this model plugged in: which keyboard is
//!   meant cannot be told (`DetectedKeyboard::units`).
//!
//! A request blocks the actor for at most about 4.5 s (two sends, each up to
//! hidapi's 1 s write timeout plus the 1.1 s reply window, and the open),
//! typically 1.1 s for a waking keyboard, and only while no keyboard is on
//! the cable.

use crate::dto::{Battery, ReceiverLink};
use kb_core::receiver::{Link, Receiver, ReceiverError, ShortPort};
use kb_protocol::receiver::{BatteryLevel, WIRE_LEN};
use kb_transport::hid::HidChannel;
use std::time::{Duration, Instant};

/// First read after the receiver appears: its collections need a moment.
pub const SETTLE: Duration = Duration::from_secs(3);
/// Between battery reads that were answered.
pub const REFRESH: Duration = Duration::from_secs(10 * 60);
/// After a read nobody answered: the keyboard is usually asleep (its sleep
/// timer) and wakes on the next key press, so ask again soon. A battery
/// read is a small RAM query, not a stored write.
pub const AFTER_NO_ANSWER: Duration = Duration::from_secs(30);
/// After the receiver's channel failed (unplugged, a write that timed out).
pub const REOPEN_AFTER: Duration = Duration::from_secs(30);

/// A write with no receiver to send it through.
pub const ERR_NO_RECEIVER: &str = "no keyboard on the USB cable or behind the 2.4 GHz receiver";
/// A write the keyboard did not acknowledge (asleep, off, out of range).
pub const ERR_NO_ANSWER: &str =
    "the keyboard did not answer through the 2.4 GHz receiver; press a key to wake it and try again";

/// Whether the actor may talk to the receiver right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Allowed {
    /// A keyboard is on the cable: it is in wired mode.
    pub wired: bool,
    /// A game wants the keyboard left alone.
    pub quiet: bool,
    /// A game's session runs (quiet or not): no radio traffic that can
    /// wait. This holds background reads only, never a profile switch.
    pub gaming: bool,
    /// Live lights stream (to the keyboard on the cable).
    pub streaming: bool,
}

impl Allowed {
    fn now(self) -> bool {
        !self.wired && !self.quiet && !self.gaming && !self.streaming
    }
}

/// What came of one [`ReceiverSession::tick`].
#[derive(Debug, Clone, PartialEq)]
pub enum Tick {
    /// Nothing was sent.
    Idle,
    /// A new battery reading.
    Battery(Battery),
    /// Asked, but no usable level (no answer, an invalid reply, a level
    /// that is not a percentage, a channel that failed).
    Failed,
}

/// A wireless key write that stopped before every frame was confirmed: how
/// many keys the keyboard took, and why the rest did not go.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyWriteFailure {
    pub confirmed: usize,
    pub message: String,
}

/// The receiver the actor talks to, and when it next may.
pub struct ReceiverSession<P: ShortPort = HidChannel> {
    /// The command channel of the one receiver there is.
    path: Option<String>,
    open: Option<(String, Receiver<P>)>,
    battery: Option<Battery>,
    link: Link,
    next_read: Option<Instant>,
    reopen_after: Option<Instant>,
}

impl<P: ShortPort> Default for ReceiverSession<P> {
    fn default() -> Self {
        Self { path: None, open: None, battery: None, link: Link::Unknown, next_read: None, reopen_after: None }
    }
}

impl<P: ShortPort> ReceiverSession<P> {
    /// The receiver's command channel as enumeration found it (`None`: no
    /// receiver, or more than one). A new path starts over.
    pub fn set_path(&mut self, path: Option<String>, now: Instant) {
        if path == self.path {
            return;
        }
        if path.is_some() {
            tracing::info!("2.4 GHz receiver found");
        } else if self.path.is_some() {
            tracing::info!("2.4 GHz receiver gone");
        }
        *self = Self { next_read: path.as_ref().map(|_| now + SETTLE), path, ..Self::default() };
    }

    /// The last battery reading through the receiver, if any.
    pub fn battery(&self) -> Option<&Battery> {
        self.battery.as_ref()
    }

    /// What the UI shows about the keyboard behind the receiver.
    pub fn link(&self) -> Option<ReceiverLink> {
        self.path.as_ref().map(|_| match self.link {
            Link::Unknown => ReceiverLink::Unknown,
            Link::Reachable => ReceiverLink::Reachable,
            Link::Unreachable => ReceiverLink::Unreachable,
        })
    }

    /// Read the battery if one is due and allowed. `open` opens the channel
    /// at a path; `now_ms` stamps the reading.
    pub fn tick(
        &mut self,
        now: Instant,
        allowed: Allowed,
        now_ms: u64,
        open: impl FnOnce(&str) -> Result<Receiver<P>, String>,
    ) -> Tick {
        let Some(path) = self.path.clone() else { return Tick::Idle };
        if !allowed.now() || self.next_read.is_some_and(|at| now < at) {
            return Tick::Idle;
        }
        if self.open.as_ref().is_none_or(|(p, _)| *p != path) {
            if self.reopen_after.is_some_and(|at| now < at) {
                return Tick::Idle;
            }
            match open(&path) {
                Ok(r) => self.open = Some((path.clone(), r)),
                Err(e) => {
                    tracing::warn!("receiver channel not opened: {e}");
                    self.reopen_after = Some(now + REOPEN_AFTER);
                    self.next_read = Some(now + REOPEN_AFTER);
                    return Tick::Failed;
                }
            }
        }
        let (_, rx) = self.open.as_mut().expect("opened above");
        let result = rx.battery();
        self.link = rx.link();
        match result {
            Ok(BatteryLevel::Percent(percent)) => {
                self.next_read = Some(now + REFRESH);
                let b = Battery { percent, read_at_ms: now_ms };
                self.battery = Some(b.clone());
                tracing::debug!(percent, "receiver battery");
                Tick::Battery(b)
            }
            Ok(BatteryLevel::Unresolved(raw)) => {
                // Not a percentage: not shown, not guessed at.
                tracing::info!(raw = format_args!("{raw:02X}"), "receiver battery level not a percentage");
                self.next_read = Some(now + REFRESH);
                Tick::Failed
            }
            Err(ReceiverError::NoAnswer) => {
                tracing::debug!("keyboard behind the receiver did not answer");
                self.next_read = Some(now + AFTER_NO_ANSWER);
                Tick::Failed
            }
            Err(e) => {
                tracing::warn!("receiver battery read failed: {e}");
                if e.needs_reopen() {
                    self.open = None;
                    self.link = Link::Unknown;
                    self.reopen_after = Some(now + REOPEN_AFTER);
                }
                self.next_read = Some(now + if e.needs_reopen() { REOPEN_AFTER } else { AFTER_NO_ANSWER });
                Tick::Failed
            }
        }
    }

    /// Store a global lighting effect on the keyboard behind the receiver
    /// (flash). The caller's request, not a background read: it goes now,
    /// whatever the read schedule says. `open` opens the channel.
    pub fn apply_effect(
        &mut self,
        now: Instant,
        settings: &kb_protocol::sonix::EffectSettings,
        open: impl FnOnce(&str) -> Result<Receiver<P>, String>,
    ) -> Result<(), String> {
        let path = self.path.clone().ok_or(ERR_NO_RECEIVER)?;
        if self.open.as_ref().is_none_or(|(p, _)| *p != path) {
            match open(&path) {
                Ok(r) => self.open = Some((path, r)),
                Err(e) => {
                    self.reopen_after = Some(now + REOPEN_AFTER);
                    return Err(format!("receiver not opened: {e}"));
                }
            }
        }
        let (_, rx) = self.open.as_mut().expect("opened above");
        let result = rx.apply_effect(settings);
        self.link = rx.link();
        match result {
            Ok(frame) => {
                tracing::info!(
                    mode = settings.mode,
                    frame = %kb_transport::hid::hex(&frame),
                    "effect stored through the receiver (keyboard answered first)"
                );
                Ok(())
            }
            Err(ReceiverError::NoAnswer) => {
                // The keyboard is away: a battery read due now would only
                // block the actor again.
                self.next_read = Some(self.next_read.unwrap_or(now).max(now + AFTER_NO_ANSWER));
                Err(ERR_NO_ANSWER.into())
            }
            Err(e) => {
                tracing::warn!("effect through the receiver failed: {e}");
                if e.needs_reopen() {
                    self.open = None;
                    self.link = Link::Unknown;
                    self.reopen_after = Some(now + REOPEN_AFTER);
                    self.next_read = Some(self.next_read.unwrap_or(now).max(now + REOPEN_AFTER));
                }
                Err(e.to_string())
            }
        }
    }

    /// Store the keyboard's options (`07 10`) on the keyboard behind the
    /// receiver (one stored write; see `kb_core::receiver::apply_settings`).
    /// `open` opens the channel. The caller's request, not a background
    /// read: it goes now. The keyboard is asked its battery first; no
    /// answer: nothing is sent. Returns only once the frame was echoed.
    pub fn apply_settings(
        &mut self,
        now: Instant,
        frame: &[u8; WIRE_LEN],
        open: impl FnOnce(&str) -> Result<Receiver<P>, String>,
    ) -> Result<(), String> {
        let path = self.path.clone().ok_or(ERR_NO_RECEIVER)?;
        if self.open.as_ref().is_none_or(|(p, _)| *p != path) {
            match open(&path) {
                Ok(r) => self.open = Some((path, r)),
                Err(e) => {
                    self.reopen_after = Some(now + REOPEN_AFTER);
                    return Err(format!("receiver not opened: {e}"));
                }
            }
        }
        let (_, rx) = self.open.as_mut().expect("opened above");
        let result = rx.apply_settings(frame);
        self.link = rx.link();
        match result {
            Ok(frame) => {
                tracing::info!(
                    frame = %kb_transport::hid::hex(&frame),
                    "keyboard settings stored through the receiver (keyboard answered first)"
                );
                Ok(())
            }
            Err(ReceiverError::NoAnswer) => {
                // The keyboard is away: a battery read due now would only
                // block the actor again.
                self.next_read = Some(self.next_read.unwrap_or(now).max(now + AFTER_NO_ANSWER));
                Err(ERR_NO_ANSWER.into())
            }
            Err(e) => {
                tracing::warn!("keyboard settings through the receiver failed: {e}");
                if e.needs_reopen() {
                    self.open = None;
                    self.link = Link::Unknown;
                    self.reopen_after = Some(now + REOPEN_AFTER);
                    self.next_read = Some(self.next_read.unwrap_or(now).max(now + REOPEN_AFTER));
                }
                Err(e.to_string())
            }
        }
    }

    /// When the next read may fall due (for the actor's sleep).
    #[cfg(test)]
    fn next_read(&self) -> Option<Instant> {
        self.next_read
    }

    /// Whether a receiver is known (its command channel was enumerated).
    pub fn is_present(&self) -> bool {
        self.path.is_some()
    }

    /// The open channel at `path`, opening it if needed. Shared by the
    /// caller's requests below.
    fn opened(
        &mut self,
        now: Instant,
        open: impl FnOnce(&str) -> Result<Receiver<P>, String>,
    ) -> Result<&mut Receiver<P>, String> {
        let path = self.path.clone().ok_or(ERR_NO_RECEIVER)?;
        if self.open.as_ref().is_none_or(|(p, _)| *p != path) {
            match open(&path) {
                Ok(r) => self.open = Some((path, r)),
                Err(e) => {
                    self.reopen_after = Some(now + REOPEN_AFTER);
                    return Err(format!("receiver not opened: {e}"));
                }
            }
        }
        Ok(&mut self.open.as_mut().expect("opened above").1)
    }

    /// Send `frames` as a stored page sequence (keymap or per-key colours)
    /// and wait until every page echoed. The caller keeps its record as it
    /// was unless this returns `Ok`.
    fn apply_pages(
        &mut self,
        now: Instant,
        frames: &[[u8; WIRE_LEN]],
        open: impl FnOnce(&str) -> Result<Receiver<P>, String>,
        apply: impl FnOnce(&mut Receiver<P>, &[[u8; WIRE_LEN]]) -> kb_core::receiver::Result<()>,
        what: &str,
    ) -> Result<(), String> {
        let (result, link) = {
            let rx = self.opened(now, open)?;
            let result = apply(rx, frames);
            (result, rx.link())
        };
        self.link = link;
        match result {
            Ok(()) => {
                tracing::info!(pages = frames.len(), "{what} stored through the receiver (each echoed)");
                Ok(())
            }
            Err(ReceiverError::NoAnswer) => {
                self.next_read = Some(self.next_read.unwrap_or(now).max(now + AFTER_NO_ANSWER));
                Err(ERR_NO_ANSWER.into())
            }
            Err(e) => {
                tracing::warn!("{what} through the receiver failed: {e}");
                if e.needs_reopen() {
                    self.open = None;
                    self.link = Link::Unknown;
                    self.reopen_after = Some(now + REOPEN_AFTER);
                    self.next_read = Some(self.next_read.unwrap_or(now).max(now + REOPEN_AFTER));
                }
                Err(e.to_string())
            }
        }
    }

    /// Send one whole keymap layer (`10`/`12` pages) as one stored write.
    pub fn apply_keymap_pages(
        &mut self,
        now: Instant,
        frames: &[[u8; WIRE_LEN]],
        open: impl FnOnce(&str) -> Result<Receiver<P>, String>,
    ) -> Result<(), String> {
        self.apply_pages(now, frames, open, Receiver::apply_keymap_pages, "keymap layer")
    }

    /// Send per-key colour pages (the `05 10 00 80` header and `14` pages)
    /// as one stored write.
    pub fn apply_per_key_pages(
        &mut self,
        now: Instant,
        frames: &[[u8; WIRE_LEN]],
        open: impl FnOnce(&str) -> Result<Receiver<P>, String>,
    ) -> Result<(), String> {
        self.apply_pages(now, frames, open, Receiver::apply_per_key_pages, "per-key colours")
    }

    /// Set the keyboard's clock (`0C 10`) as one stored write.
    pub fn apply_clock(
        &mut self,
        now: Instant,
        frame: &[u8; WIRE_LEN],
        open: impl FnOnce(&str) -> Result<Receiver<P>, String>,
    ) -> Result<(), String> {
        let (result, link) = {
            let rx = self.opened(now, open)?;
            let result = rx.apply_clock(frame);
            (result, rx.link())
        };
        self.link = link;
        match result {
            Ok(frame) => {
                tracing::info!(
                    frame = %kb_transport::hid::hex(&frame),
                    "clock set through the receiver (keyboard answered first)"
                );
                Ok(())
            }
            Err(ReceiverError::NoAnswer) => {
                self.next_read = Some(self.next_read.unwrap_or(now).max(now + AFTER_NO_ANSWER));
                Err(ERR_NO_ANSWER.into())
            }
            Err(e) => {
                tracing::warn!("clock through the receiver failed: {e}");
                if e.needs_reopen() {
                    self.open = None;
                    self.link = Link::Unknown;
                    self.reopen_after = Some(now + REOPEN_AFTER);
                    self.next_read = Some(self.next_read.unwrap_or(now).max(now + REOPEN_AFTER));
                }
                Err(e.to_string())
            }
        }
    }

    /// Stream one music frame (`0B 1C`): RAM only, no battery read, no echo
    /// awaited. Best effort: a failure is a skipped frame, not a request
    /// failure, and a transport error drops the handle for the next request.
    pub fn stream_music(
        &mut self,
        now: Instant,
        frame: &[u8; WIRE_LEN],
        open: impl FnOnce(&str) -> Result<Receiver<P>, String>,
    ) -> Result<(), String> {
        let result = {
            let rx = self.opened(now, open)?;
            rx.stream_music(frame)
        };
        if let Err(e) = &result {
            if e.needs_reopen() {
                tracing::warn!("music stream through the receiver failed: {e}");
                self.open = None;
                self.link = Link::Unknown;
                self.reopen_after = Some(now + REOPEN_AFTER);
            }
        }
        result.map_err(|e| e.to_string())
    }

    /// Store the key frames `frames` (one remapped key each, on either
    /// layer) on the keyboard behind the receiver, in order. `open` opens the
    /// channel.
    ///
    /// The caller's request, not a background read: it goes now, whatever
    /// the read schedule says. Returns how many frames the keyboard
    /// confirmed; a failure carries that count too, so the caller can record
    /// exactly what the keyboard took (a partial failure leaves an accurate
    /// record).
    pub fn apply_keys(
        &mut self,
        now: Instant,
        frames: &[[u8; WIRE_LEN]],
        open: impl FnOnce(&str) -> Result<Receiver<P>, String>,
    ) -> Result<usize, KeyWriteFailure> {
        let Some(path) = self.path.clone() else {
            return Err(KeyWriteFailure { confirmed: 0, message: ERR_NO_RECEIVER.into() });
        };
        if self.open.as_ref().is_none_or(|(p, _)| *p != path) {
            match open(&path) {
                Ok(r) => self.open = Some((path, r)),
                Err(e) => {
                    self.reopen_after = Some(now + REOPEN_AFTER);
                    return Err(KeyWriteFailure { confirmed: 0, message: format!("receiver not opened: {e}") });
                }
            }
        }
        let (_, rx) = self.open.as_mut().expect("opened above");
        let result = rx.apply_keys(frames);
        self.link = rx.link();
        match result {
            Ok(confirmed) => {
                tracing::info!(keys = confirmed, "keymap keys stored through the receiver (keyboard answered first)");
                Ok(confirmed)
            }
            Err(failure) => {
                let confirmed = failure.confirmed;
                let message = match &failure.error {
                    ReceiverError::NoAnswer => {
                        // The keyboard is away: a battery read due now would
                        // only block the actor again.
                        self.next_read = Some(self.next_read.unwrap_or(now).max(now + AFTER_NO_ANSWER));
                        ERR_NO_ANSWER.to_string()
                    }
                    e => {
                        tracing::warn!("keymap keys through the receiver failed: {e}");
                        if e.needs_reopen() {
                            self.open = None;
                            self.link = Link::Unknown;
                            self.reopen_after = Some(now + REOPEN_AFTER);
                            self.next_read = Some(self.next_read.unwrap_or(now).max(now + REOPEN_AFTER));
                        }
                        e.to_string()
                    }
                };
                Err(KeyWriteFailure { confirmed, message })
            }
        }
    }

    /// Upload the macro image pages `frames` (`09 SIZE PAGE`) to the
    /// keyboard behind the receiver, in order. `open` opens the channel.
    ///
    /// The caller's request, not a background read: it goes now, whatever
    /// the read schedule says. The battery is read first (no answer: no page
    /// is sent). Every page must be confirmed; a page with no echo is sent
    /// once more, and a page still silent stops the upload
    /// ([`kb_core::receiver::ReceiverError::MacroInterrupted`]). The caller
    /// records the macros only when this returns `Ok`.
    pub fn apply_macro_pages(
        &mut self,
        now: Instant,
        frames: &[[u8; WIRE_LEN]],
        open: impl FnOnce(&str) -> Result<Receiver<P>, String>,
    ) -> Result<(), String> {
        let Some(path) = self.path.clone() else { return Err(ERR_NO_RECEIVER.into()) };
        if self.open.as_ref().is_none_or(|(p, _)| *p != path) {
            match open(&path) {
                Ok(r) => self.open = Some((path, r)),
                Err(e) => {
                    self.reopen_after = Some(now + REOPEN_AFTER);
                    return Err(format!("receiver not opened: {e}"));
                }
            }
        }
        let (_, rx) = self.open.as_mut().expect("opened above");
        let result = rx.apply_macro_pages(frames);
        self.link = rx.link();
        match result {
            Ok(()) => {
                tracing::info!(pages = frames.len(), "macro pages stored through the receiver (each answered)");
                Ok(())
            }
            Err(ReceiverError::NoAnswer) => {
                // The keyboard is away: a battery read due now would only
                // block the actor again.
                self.next_read = Some(self.next_read.unwrap_or(now).max(now + AFTER_NO_ANSWER));
                Err(ERR_NO_ANSWER.into())
            }
            Err(e) => {
                tracing::warn!("macro pages through the receiver failed: {e}");
                if e.needs_reopen() {
                    self.open = None;
                    self.link = Link::Unknown;
                    self.reopen_after = Some(now + REOPEN_AFTER);
                    self.next_read = Some(self.next_read.unwrap_or(now).max(now + REOPEN_AFTER));
                }
                Err(e.to_string())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kb_protocol::receiver::{self as proto, WIRE_LEN};
    use kb_transport::TransportError;
    use std::cell::RefCell;
    use std::rc::Rc;

    /// What the fake keyboard does; shared so a test can change it between
    /// ticks.
    #[derive(Default)]
    struct State {
        sends: usize,
        asleep: bool,
        unplugged: bool,
        level: u8,
        /// No answer from this send on (1-based).
        mute_from: Option<usize>,
        /// This one send gets no answer unless `mute_from` already covers it.
        mute_at: Option<usize>,
    }

    struct Port(Rc<RefCell<State>>, Option<Vec<u8>>);

    impl ShortPort for Port {
        fn write(&mut self, wire: &[u8; WIRE_LEN]) -> kb_core::receiver::Result<()> {
            let s = &mut *self.0.borrow_mut();
            if s.unplugged {
                return Err(TransportError::Timeout(1000).into());
            }
            s.sends += 1;
            if !s.asleep && !s.mute_from.is_some_and(|from| s.sends >= from) && s.mute_at != Some(s.sends) {
                let mut r = *wire;
                r[4] = s.level;
                r[32] = proto::checksum(&r);
                self.1 = Some(r[1..].to_vec());
            }
            Ok(())
        }
        fn read(&mut self, _: Duration) -> kb_core::receiver::Result<Option<Vec<u8>>> {
            Ok(self.1.take())
        }
    }

    const FREE: Allowed = Allowed { wired: false, quiet: false, gaming: false, streaming: false };

    fn session(t0: Instant) -> ReceiverSession<Port> {
        let mut s = ReceiverSession::default();
        s.set_path(Some("rx".into()), t0);
        s
    }

    fn tick(s: &mut ReceiverSession<Port>, st: &Rc<RefCell<State>>, at: Instant, allowed: Allowed) -> Tick {
        let st = st.clone();
        s.tick(at, allowed, 1, move |_| Ok(Receiver::new(Port(st, None))))
    }

    #[test]
    fn reads_after_settling_then_seldom() {
        let st = Rc::new(RefCell::new(State { level: 92, ..State::default() }));
        let t0 = Instant::now();
        let mut s = session(t0);
        assert_eq!(tick(&mut s, &st, t0, FREE), Tick::Idle, "the receiver needs a moment");
        assert_eq!(tick(&mut s, &st, t0 + SETTLE, FREE), Tick::Battery(Battery { percent: 92, read_at_ms: 1 }));
        assert_eq!(s.link(), Some(ReceiverLink::Reachable));
        // Enumeration runs every 2 s; no request until REFRESH has passed.
        for secs in (2..REFRESH.as_secs()).step_by(2) {
            assert_eq!(tick(&mut s, &st, t0 + SETTLE + Duration::from_secs(secs), FREE), Tick::Idle);
        }
        assert_eq!(st.borrow().sends, 1);
        assert!(matches!(tick(&mut s, &st, t0 + SETTLE + REFRESH, FREE), Tick::Battery(_)));
        assert_eq!(st.borrow().sends, 2);
    }

    #[test]
    fn games_the_cable_and_live_lights_keep_it_silent() {
        let st = Rc::new(RefCell::new(State { level: 50, ..State::default() }));
        let t0 = Instant::now();
        for blocked in [
            Allowed { quiet: true, ..FREE },
            Allowed { gaming: true, ..FREE },
            Allowed { wired: true, ..FREE },
            Allowed { streaming: true, ..FREE },
        ] {
            let mut s = session(t0);
            for secs in 0..3600 {
                assert_eq!(tick(&mut s, &st, t0 + Duration::from_secs(secs), blocked), Tick::Idle);
            }
            // The read waited; it goes once allowed, and only once.
            let later = t0 + Duration::from_secs(3600);
            assert!(matches!(tick(&mut s, &st, later, FREE), Tick::Battery(_)));
            assert_eq!(tick(&mut s, &st, later, FREE), Tick::Idle);
        }
        assert_eq!(st.borrow().sends, 4);
    }

    #[test]
    fn a_silent_keyboard_is_asked_rarely() {
        let st = Rc::new(RefCell::new(State { asleep: true, ..State::default() }));
        let t0 = Instant::now();
        let mut s = session(t0);
        assert_eq!(tick(&mut s, &st, t0 + SETTLE, FREE), Tick::Failed);
        assert_eq!(s.link(), Some(ReceiverLink::Unreachable));
        assert_eq!(st.borrow().sends, kb_core::receiver::ATTEMPTS as usize);
        assert_eq!(s.next_read(), Some(t0 + SETTLE + AFTER_NO_ANSWER));
        assert_eq!(tick(&mut s, &st, t0 + SETTLE + AFTER_NO_ANSWER / 2, FREE), Tick::Idle);
        st.borrow_mut().asleep = false;
        st.borrow_mut().level = 70;
        assert!(matches!(tick(&mut s, &st, t0 + SETTLE + AFTER_NO_ANSWER, FREE), Tick::Battery(_)));
        assert_eq!(s.link(), Some(ReceiverLink::Reachable));
    }

    #[test]
    fn a_failed_channel_is_reopened_after_a_pause() {
        let st = Rc::new(RefCell::new(State { unplugged: true, level: 10, ..State::default() }));
        let t0 = Instant::now();
        let mut s = session(t0);
        assert_eq!(tick(&mut s, &st, t0 + SETTLE, FREE), Tick::Failed);
        assert!(s.open.is_none(), "the handle is dropped");
        let opened = Rc::new(RefCell::new(0));
        let reopen = |s: &mut ReceiverSession<Port>, at| {
            let (st, opened) = (st.clone(), opened.clone());
            s.tick(at, FREE, 1, move |_| {
                *opened.borrow_mut() += 1;
                Ok(Receiver::new(Port(st, None)))
            })
        };
        assert_eq!(reopen(&mut s, t0 + SETTLE + Duration::from_secs(1)), Tick::Idle);
        assert_eq!(*opened.borrow(), 0);
        st.borrow_mut().unplugged = false;
        let later = t0 + SETTLE + REOPEN_AFTER;
        assert!(matches!(reopen(&mut s, later), Tick::Battery(_)));
        assert_eq!(*opened.borrow(), 1);
    }

    #[test]
    fn a_receiver_that_cannot_open_waits_too() {
        let t0 = Instant::now();
        let mut s: ReceiverSession<Port> = ReceiverSession::default();
        s.set_path(Some("rx".into()), t0);
        assert_eq!(s.tick(t0 + SETTLE, FREE, 1, |_| Err("layout".into())), Tick::Failed);
        assert_eq!(s.tick(t0 + SETTLE + Duration::from_secs(5), FREE, 1, |_| panic!("too soon")), Tick::Idle);
    }

    #[test]
    fn no_receiver_or_a_new_one_starts_over() {
        let st = Rc::new(RefCell::new(State { level: 30, ..State::default() }));
        let t0 = Instant::now();
        let mut s = session(t0);
        assert!(matches!(tick(&mut s, &st, t0 + SETTLE, FREE), Tick::Battery(_)));
        s.set_path(None, t0 + SETTLE);
        assert_eq!(s.link(), None);
        assert!(s.battery().is_none());
        assert_eq!(tick(&mut s, &st, t0 + REFRESH * 2, FREE), Tick::Idle);
        s.set_path(Some("rx-2".into()), t0 + REFRESH * 2);
        assert_eq!(tick(&mut s, &st, t0 + REFRESH * 2, FREE), Tick::Idle, "settles first");
    }

    #[test]
    fn unresolved_levels_are_not_shown() {
        let st = Rc::new(RefCell::new(State { level: 0xFF, ..State::default() }));
        let t0 = Instant::now();
        let mut s = session(t0);
        assert_eq!(tick(&mut s, &st, t0 + SETTLE, FREE), Tick::Failed);
        assert!(s.battery().is_none());
        assert_eq!(s.link(), Some(ReceiverLink::Reachable), "it answered");
    }
    fn apply(s: &mut ReceiverSession<Port>, st: &Rc<RefCell<State>>, at: Instant) -> Result<(), String> {
        let st = st.clone();
        s.apply_effect(at, &kb_protocol::sonix::EffectSettings::factory(), move |_| Ok(Receiver::new(Port(st, None))))
    }

    #[test]
    fn an_effect_goes_at_once_and_is_confirmed() {
        let t0 = Instant::now();
        let st = Rc::new(RefCell::new(State::default()));
        let mut s = session(t0);
        // Before the first battery read is due: a user's request does not wait.
        assert_eq!(apply(&mut s, &st, t0), Ok(()));
        // The keyboard is asked first, then the frame goes.
        assert_eq!(st.borrow().sends, 2);
        assert_eq!(s.link(), Some(ReceiverLink::Reachable));
    }

    #[test]
    fn an_effect_nobody_answers_says_so() {
        let t0 = Instant::now();
        let st = Rc::new(RefCell::new(State { asleep: true, ..State::default() }));
        let mut s = session(t0);
        assert_eq!(apply(&mut s, &st, t0), Err(ERR_NO_ANSWER.to_string()));
        assert_eq!(st.borrow().sends, 2);
        assert_eq!(s.link(), Some(ReceiverLink::Unreachable));
        // The battery read that was about to fall due waits too.
        assert_eq!(tick(&mut s, &st, t0 + SETTLE, FREE), Tick::Idle);
        assert_eq!(st.borrow().sends, 2);
        assert!(s.next_read().is_some_and(|at| at >= t0 + AFTER_NO_ANSWER));
    }

    #[test]
    fn an_effect_without_a_receiver_or_on_a_broken_channel_fails_cleanly() {
        let t0 = Instant::now();
        let st = Rc::new(RefCell::new(State::default()));
        let mut none = ReceiverSession::<Port>::default();
        assert_eq!(apply(&mut none, &st, t0), Err(ERR_NO_RECEIVER.to_string()));
        let mut s = session(t0);
        st.borrow_mut().unplugged = true;
        assert!(apply(&mut s, &st, t0).is_err());
        // The handle went; the next request opens it again.
        st.borrow_mut().unplugged = false;
        assert_eq!(apply(&mut s, &st, t0), Ok(()));
    }

    fn apply_settings(
        s: &mut ReceiverSession<Port>,
        st: &Rc<RefCell<State>>,
        at: Instant,
        frame: &[u8; WIRE_LEN],
    ) -> Result<(), String> {
        let st = st.clone();
        s.apply_settings(at, frame, move |_| Ok(Receiver::new(Port(st, None))))
    }

    #[test]
    fn settings_go_at_once_after_the_battery_and_are_confirmed() {
        let t0 = Instant::now();
        let st = Rc::new(RefCell::new(State::default()));
        let mut s = session(t0);
        let frame = kb_protocol::receiver::settings_frame(1, 3, 5, [false, true, false]);
        assert_eq!(apply_settings(&mut s, &st, t0, &frame), Ok(()));
        // The battery, then the settings frame, each answered once.
        assert_eq!(st.borrow().sends, 2);
        assert_eq!(s.link(), Some(ReceiverLink::Reachable));
    }

    #[test]
    fn settings_nobody_answers_say_so_and_send_nothing() {
        let t0 = Instant::now();
        let st = Rc::new(RefCell::new(State { asleep: true, ..State::default() }));
        let mut s = session(t0);
        let frame = kb_protocol::receiver::settings_frame(0, 0, 1, [false; 3]);
        assert_eq!(apply_settings(&mut s, &st, t0, &frame), Err(ERR_NO_ANSWER.to_string()));
        // Only the battery read was tried; the settings frame never went.
        assert_eq!(st.borrow().sends, kb_core::receiver::ATTEMPTS as usize);
        assert_eq!(s.link(), Some(ReceiverLink::Unreachable));
        // The battery read that was about to fall due waits too.
        assert_eq!(tick(&mut s, &st, t0 + SETTLE, FREE), Tick::Idle);
    }

    #[test]
    fn settings_without_a_receiver_say_so() {
        let t0 = Instant::now();
        let st = Rc::new(RefCell::new(State::default()));
        let mut none = ReceiverSession::<Port>::default();
        let frame = kb_protocol::receiver::settings_frame(0, 0, 1, [false; 3]);
        assert_eq!(apply_settings(&mut none, &st, t0, &frame), Err(ERR_NO_RECEIVER.to_string()));
    }

    fn base_key(index: u8, code: u8) -> [u8; WIRE_LEN] {
        use kb_protocol::sonix::keymap::{KeyAction, Layer};
        kb_protocol::receiver::key_frame(Layer::Base, index, KeyAction::key(code)).unwrap()
    }

    fn apply_keys(
        s: &mut ReceiverSession<Port>,
        st: &Rc<RefCell<State>>,
        at: Instant,
        frames: &[[u8; WIRE_LEN]],
    ) -> Result<usize, KeyWriteFailure> {
        let st = st.clone();
        s.apply_keys(at, frames, move |_| Ok(Receiver::new(Port(st, None))))
    }

    #[test]
    fn keys_go_in_order_after_the_battery_read_and_are_confirmed() {
        let t0 = Instant::now();
        let st = Rc::new(RefCell::new(State::default()));
        let mut s = session(t0);
        let frames = [base_key(1, 0x04), base_key(2, 0x05)];
        assert_eq!(apply_keys(&mut s, &st, t0, &frames), Ok(2));
        // The battery, then each key once; the reads between are empty.
        assert_eq!(st.borrow().sends, 3);
        assert_eq!(s.link(), Some(ReceiverLink::Reachable));
    }

    #[test]
    fn a_sleeping_keyboard_takes_no_keys() {
        let t0 = Instant::now();
        let st = Rc::new(RefCell::new(State { asleep: true, ..State::default() }));
        let mut s = session(t0);
        let failure = apply_keys(&mut s, &st, t0, &[base_key(1, 0x04)]).unwrap_err();
        assert_eq!(failure.confirmed, 0);
        assert_eq!(failure.message, ERR_NO_ANSWER);
        assert_eq!(st.borrow().sends, kb_core::receiver::ATTEMPTS as usize);
        assert_eq!(s.link(), Some(ReceiverLink::Unreachable));
    }

    #[test]
    fn a_partial_failure_reports_exactly_what_the_keyboard_took() {
        // The battery (1) and the first key (2) answer; the second key (3) on
        // is silent.
        let t0 = Instant::now();
        let st = Rc::new(RefCell::new(State { mute_from: Some(3), ..State::default() }));
        let mut s = session(t0);
        let frames = [base_key(1, 0x04), base_key(2, 0x05), base_key(3, 0x06)];
        let failure = apply_keys(&mut s, &st, t0, &frames).unwrap_err();
        assert_eq!(failure.confirmed, 1);
        assert_eq!(failure.message, ERR_NO_ANSWER);
        // The battery, the first key, the second tried twice.
        assert_eq!(st.borrow().sends, 1 + 1 + kb_core::receiver::ATTEMPTS as usize);
        // The battery read that was about to fall due waits too.
        assert_eq!(tick(&mut s, &st, t0 + SETTLE, FREE), Tick::Idle);
    }

    #[test]
    fn keys_without_a_receiver_fail_cleanly() {
        let t0 = Instant::now();
        let st = Rc::new(RefCell::new(State::default()));
        let mut none = ReceiverSession::<Port>::default();
        let failure = apply_keys(&mut none, &st, t0, &[base_key(1, 0x04)]).unwrap_err();
        assert_eq!(failure.confirmed, 0);
        assert_eq!(failure.message, ERR_NO_RECEIVER);
        assert_eq!(st.borrow().sends, 0);
    }

    fn macro_pages() -> Vec<[u8; WIRE_LEN]> {
        use kb_protocol::sonix::macros::{macro_data, MacroStep, StepKind};
        let data =
            macro_data(&[vec![MacroStep::new(StepKind::KeyDown, 0x04, 20), MacroStep::new(StepKind::KeyUp, 0x04, 20)]])
                .unwrap();
        kb_protocol::receiver::macro_frames(&data).unwrap()
    }

    fn apply_macro_pages(
        s: &mut ReceiverSession<Port>,
        st: &Rc<RefCell<State>>,
        at: Instant,
        frames: &[[u8; WIRE_LEN]],
    ) -> Result<(), String> {
        let st = st.clone();
        s.apply_macro_pages(at, frames, move |_| Ok(Receiver::new(Port(st, None))))
    }

    #[test]
    fn macro_pages_go_in_order_after_the_battery_and_are_confirmed() {
        let t0 = Instant::now();
        let st = Rc::new(RefCell::new(State::default()));
        let mut s = session(t0);
        let pages = macro_pages();
        assert_eq!(apply_macro_pages(&mut s, &st, t0, &pages), Ok(()));
        // The battery, then each page once.
        assert_eq!(st.borrow().sends, 1 + pages.len());
        assert_eq!(s.link(), Some(ReceiverLink::Reachable));
    }

    #[test]
    fn a_macro_page_missed_once_is_sent_again() {
        // The battery (1) and the first page's retry (3) answer.
        let t0 = Instant::now();
        let st = Rc::new(RefCell::new(State { mute_at: Some(2), ..State::default() }));
        let mut s = session(t0);
        let pages = macro_pages();
        assert_eq!(apply_macro_pages(&mut s, &st, t0, &pages), Ok(()));
        assert_eq!(st.borrow().sends, 2 + pages.len(), "page one twice, the rest once");
        assert_eq!(s.link(), Some(ReceiverLink::Reachable));
    }

    #[test]
    fn a_macro_page_silent_twice_stops_and_says_so() {
        // The battery (1) answers; the first page (2) and its retry (3) do not.
        let t0 = Instant::now();
        let st = Rc::new(RefCell::new(State { mute_from: Some(2), ..State::default() }));
        let mut s = session(t0);
        let pages = macro_pages();
        let e = apply_macro_pages(&mut s, &st, t0, &pages).unwrap_err();
        assert!(e.starts_with("macro upload interrupted"), "{e}");
        assert_eq!(st.borrow().sends, 3, "battery + the first page twice");
        assert_eq!(s.link(), Some(ReceiverLink::Unreachable));
    }

    #[test]
    fn macros_to_a_sleeping_keyboard_send_no_pages() {
        let t0 = Instant::now();
        let st = Rc::new(RefCell::new(State { asleep: true, ..State::default() }));
        let mut s = session(t0);
        assert_eq!(apply_macro_pages(&mut s, &st, t0, &macro_pages()), Err(ERR_NO_ANSWER.to_string()));
        assert_eq!(st.borrow().sends, kb_core::receiver::ATTEMPTS as usize);
        assert_eq!(s.link(), Some(ReceiverLink::Unreachable));
    }

    #[test]
    fn macro_pages_without_a_receiver_fail_cleanly() {
        let t0 = Instant::now();
        let st = Rc::new(RefCell::new(State::default()));
        let mut none = ReceiverSession::<Port>::default();
        assert_eq!(apply_macro_pages(&mut none, &st, t0, &macro_pages()), Err(ERR_NO_RECEIVER.to_string()));
        assert_eq!(st.borrow().sends, 0);
    }

    fn keymap_pages() -> Vec<[u8; WIRE_LEN]> {
        use kb_protocol::sonix::keymap::{keymap_table, KeyAction, Layer};
        let table = keymap_table([(1, KeyAction::key(0x04))]).unwrap();
        kb_protocol::receiver::keymap_frames(Layer::Base, &table)
    }

    fn per_key_pages() -> Vec<[u8; WIRE_LEN]> {
        let mut table = [0u8; 576];
        table[574..].copy_from_slice(&[0xAA, 0x55]);
        kb_protocol::receiver::per_key_frames(5, &table).unwrap()
    }

    #[test]
    fn a_whole_keymap_layer_goes_at_once_and_is_confirmed() {
        let t0 = Instant::now();
        let st = Rc::new(RefCell::new(State::default()));
        let mut s = session(t0);
        let pages = keymap_pages();
        assert_eq!(s.apply_keymap_pages(t0, &pages, |_| Ok(Receiver::new(Port(st.clone(), None)))), Ok(()));
        // The battery, then each page once.
        assert_eq!(st.borrow().sends, 1 + pages.len());
        assert_eq!(s.link(), Some(ReceiverLink::Reachable));
    }

    #[test]
    fn a_keymap_page_silent_twice_is_reported() {
        let t0 = Instant::now();
        let st = Rc::new(RefCell::new(State { mute_from: Some(2), ..State::default() }));
        let mut s = session(t0);
        let e = s.apply_keymap_pages(t0, &keymap_pages(), |_| Ok(Receiver::new(Port(st.clone(), None)))).unwrap_err();
        assert!(e.starts_with("keymap upload interrupted"), "{e}");
        assert_eq!(st.borrow().sends, 3, "battery + first page twice");
    }

    #[test]
    fn per_key_colours_go_at_once_and_are_confirmed() {
        let t0 = Instant::now();
        let st = Rc::new(RefCell::new(State::default()));
        let mut s = session(t0);
        let pages = per_key_pages();
        assert_eq!(s.apply_per_key_pages(t0, &pages, |_| Ok(Receiver::new(Port(st.clone(), None)))), Ok(()));
        assert_eq!(st.borrow().sends, 1 + pages.len());
    }

    #[test]
    fn the_clock_goes_after_the_battery_and_is_confirmed() {
        let t0 = Instant::now();
        let st = Rc::new(RefCell::new(State::default()));
        let mut s = session(t0);
        let t = kb_protocol::receiver::ClockCandidate {
            year: 2026,
            month: 12,
            day: 11,
            hour: 9,
            minute: 0,
            second: 0,
            weekday: 4,
        };
        let frame = kb_protocol::receiver::clock_candidate(&t).unwrap();
        assert_eq!(s.apply_clock(t0, &frame, |_| Ok(Receiver::new(Port(st.clone(), None)))), Ok(()));
        assert_eq!(st.borrow().sends, 2, "battery then the frame");
    }

    #[test]
    fn a_music_frame_is_one_write_without_the_battery() {
        let t0 = Instant::now();
        let st = Rc::new(RefCell::new(State::default()));
        let mut s = session(t0);
        let frame = kb_protocol::receiver::music_frame(4, 0, 100, &[40; 21]);
        assert_eq!(s.stream_music(t0, &frame, |_| Ok(Receiver::new(Port(st.clone(), None)))), Ok(()));
        assert_eq!(st.borrow().sends, 1, "no battery read, one frame");
    }
}

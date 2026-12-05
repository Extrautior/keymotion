//! A simulated "AA" keyboard for developing the family without one (plan
//! K-11), in a debug build made with the `sim` feature (`pnpm tauri dev
//! --features sim`). `KEYMOTION_SIM` names it:
//!
//! * `aa769`: the AK980 PRO on firmware 769 (USB 0C45:8039);
//! * `aa8802`: the AK980 V2 PRO of issue #221 (USB 0C45:8802, firmware
//!   0x0129), as far as it is known: its own name, ids, descriptors and
//!   device information on the 769 board's behaviour (kb_core
//!   `Sim::ak980_v2_pro`).
//!
//! The device actor then lists this keyboard and nothing else: no HID
//! device is enumerated or opened and Bluetooth is not scanned, so a real
//! keyboard on the same computer is never reached (driver.rs `Ports::Sim`).
//! The app also runs under its own identifier (`dev.keymotion.sim`), with
//! its own data folder, log folder and single-instance lock, beside an
//! installed copy.
//!
//! The keyboard starts as AJAZZ's 769 updater leaves it (per-key table and
//! macros all 00). `KEYMOTION_SIM_FAULTS` (comma-separated) makes it
//! misbehave: `insane` (an unknown effect mode: read-only), `silent` (no
//! answer to the device information), `color-unknown` (another tool wrote
//! the effect, so its colour reads back white), `erased` (a per-key table
//! never programmed: all FF), `booting` (its power-on animation runs for
//! 3 s after the app starts: writes meanwhile are dropped).
//!
//! Release builds never contain this module: it needs the `sim` feature,
//! which does not build without debug assertions (lib.rs).

use crate::aa::AaPort;
use kb_core::aa::sim::{Faults, Sim};
use kb_core::aa::UsbIdentity;
use kb_transport::hid::{Bus, HidInterface};

/// The environment variable that turns the simulator on.
pub const ENV: &str = "KEYMOTION_SIM";
/// Faults to simulate.
pub const ENV_FAULTS: &str = "KEYMOTION_SIM_FAULTS";
/// The identifier the app runs under meanwhile.
pub const IDENTIFIER: &str = "dev.keymotion.sim";

const COMMAND: &str = "sim:aa769:ff68";
const DISPLAY: &str = "sim:aa769:ff67";
const KEYBOARD: &str = "sim:aa769:keyboard";
const V2_PRO_COMMAND: &str = "sim:aa8802:ff68";
const V2_PRO_DISPLAY: &str = "sim:aa8802:ff67";
const V2_PRO_KEYBOARD: &str = "sim:aa8802:keyboard";

// Firmware 769's collections, from its "Request support" report (#154).
const FF68: &str = "06 68 FF 09 61 A1 01 09 62 15 00 26 FF 00 75 08 95 40 81 02 09 63 15 00 26 FF 00 75 08 95 40 91 \
                    02 C0";
const FF67: &str = "06 67 FF 09 61 A1 01 09 64 15 00 26 FF 00 75 08 95 40 81 02 09 63 15 00 26 FF 00 75 08 96 08 10 \
                    91 02 09 62 15 00 26 FF 00 75 08 95 40 B1 02 C0";
// The AK980 V2 PRO's screen collection, from its "Request support" report
// (#221): 769's with the input and output usages swapped. Its FF68 is 769's.
const V2_PRO_FF67: &str = "06 67 FF 09 61 A1 01 09 63 15 00 26 FF 00 75 08 95 40 81 02 09 64 15 00 26 FF 00 75 08 96 \
                           08 10 91 02 09 62 15 00 26 FF 00 75 08 95 40 B1 02 C0";

fn hex(s: &str) -> Vec<u8> {
    s.split_whitespace().filter_map(|b| u8::from_str_radix(b, 16).ok()).collect()
}

/// A keyboard the simulator can be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Board {
    /// `aa769`: the AK980 PRO on firmware 769.
    Ak980,
    /// `aa8802`: the AK980 V2 PRO.
    V2Pro,
}

impl Board {
    fn named(name: &str) -> Option<Self> {
        match name {
            "aa769" => Some(Self::Ak980),
            "aa8802" => Some(Self::V2Pro),
            _ => None,
        }
    }

    fn sim(self) -> Sim {
        match self {
            Self::Ak980 => Sim::ak980(),
            Self::V2Pro => Sim::ak980_v2_pro(),
        }
    }

    fn usb(self) -> UsbIdentity {
        match self {
            Self::Ak980 => Sim::usb(),
            Self::V2Pro => Sim::v2_pro_usb(),
        }
    }

    /// Product and maker strings, as each keyboard's report gives them.
    fn names(self) -> (&'static str, &'static str) {
        match self {
            Self::Ak980 => ("AK980 PRO", "SONiX"),
            Self::V2Pro => ("AJAZZ AK980 V2 PRO", "SONiX."),
        }
    }

    /// Paths of the keyboard, command and screen collections.
    fn paths(self) -> [&'static str; 3] {
        match self {
            Self::Ak980 => [KEYBOARD, COMMAND, DISPLAY],
            Self::V2Pro => [V2_PRO_KEYBOARD, V2_PRO_COMMAND, V2_PRO_DISPLAY],
        }
    }

    fn display_descriptor(self) -> &'static str {
        match self {
            Self::Ak980 => FF67,
            Self::V2Pro => V2_PRO_FF67,
        }
    }
}

/// A simulated keyboard on the cable.
pub struct SimBoard {
    board: Board,
    sim: Sim,
    /// Tests: every command channel opened from now on fails its writes,
    /// as a keyboard whose USB handle died while it stays listed.
    #[cfg(test)]
    pub dead: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// Tests: command channels opened so far.
    #[cfg(test)]
    pub opened: std::sync::Arc<std::sync::atomic::AtomicUsize>,
}

impl SimBoard {
    /// The keyboard `name` asks for (`aa769`, `aa8802`), misbehaving as
    /// `faults` says.
    pub fn new(name: &str, faults: &str) -> Result<Self, String> {
        let Some(board) = Board::named(name) else {
            return Err(format!("{ENV}={name}: the simulator knows `aa769` and `aa8802`"));
        };
        let sim = board.sim();
        {
            let mut s = sim.state();
            for fault in faults.split(',').map(str::trim).filter(|f| !f.is_empty()) {
                match fault {
                    // An effect mode the sanity check does not know.
                    "insane" => s.effect[0] = 99,
                    "silent" => s.faults = Faults { silent_info: true, ..s.faults.clone() },
                    "erased" => s.erased_per_key(),
                    "booting" => s.power_on(std::time::Duration::from_secs(3)),
                    "color-unknown" => {
                        let e = s.effect;
                        s.set_effect_by_another_tool(e);
                    }
                    other => return Err(format!("{ENV_FAULTS}: unknown fault `{other}`")),
                }
            }
        }
        Ok(Self {
            board,
            sim,
            #[cfg(test)]
            dead: Default::default(),
            #[cfg(test)]
            opened: Default::default(),
        })
    }

    /// The keyboard from the environment, if it asks for one.
    pub fn from_env() -> Option<Result<Self, String>> {
        Self::from_vars(std::env::var(ENV).ok(), std::env::var(ENV_FAULTS).ok())
    }

    fn from_vars(name: Option<String>, faults: Option<String>) -> Option<Result<Self, String>> {
        let name = name.filter(|v| !v.trim().is_empty())?;
        Some(Self::new(name.trim(), &faults.unwrap_or_default()))
    }

    /// The simulated keyboard (what it holds and received).
    #[cfg(test)]
    pub fn sim(&self) -> &Sim {
        &self.sim
    }

    pub fn usb(&self) -> UsbIdentity {
        self.board.usb()
    }

    /// Its collections, as the OS would list them: the keyboard, FF68 and
    /// FF67, with the keyboard's name and USB ids ("AK980 PRO", `0C45:8039`
    /// at release 0x0301; "AJAZZ AK980 V2 PRO", `0C45:8802` at 0x0129).
    pub fn interfaces(&self) -> Vec<HidInterface> {
        let usb = self.usb();
        let (product, maker) = self.board.names();
        let [keyboard, command, display] = self.board.paths();
        [(0x0001, 0x0006, keyboard), (0xFF68, 0x0061, command), (0xFF67, 0x0061, display)]
            .into_iter()
            .map(|(usage_page, usage, path)| HidInterface {
                vid: 0x0C45,
                pid: usb.pid,
                release: usb.release,
                usage_page,
                usage,
                interface_number: -1,
                bus: Bus::Usb,
                manufacturer: Some(maker.into()),
                product: Some(product.into()),
                serial: None,
                path: path.into(),
            })
            .collect()
    }

    pub fn report_descriptor_at(&self, path: &str) -> Result<Vec<u8>, String> {
        let [_, command, display] = self.board.paths();
        match path {
            p if p == command => Ok(hex(FF68)),
            p if p == display => Ok(hex(self.board.display_descriptor())),
            _ => Err("no descriptor".into()),
        }
    }

    pub fn command_port(&self, path: &str) -> Result<AaPort, String> {
        let [_, command, _] = self.board.paths();
        #[cfg(test)]
        {
            use std::sync::atomic::Ordering;
            self.opened.fetch_add(1, Ordering::SeqCst);
            if path == command && self.dead.load(Ordering::SeqCst) {
                return Ok(AaPort::new(crate::aa::tests::Dying { port: self.sim.command(), left: 0 }));
            }
        }
        match path {
            p if p == command => Ok(AaPort::new(self.sim.command())),
            _ => Err("keyboard disconnected".into()),
        }
    }

    pub fn display_port(&self, path: &str) -> Result<AaPort, String> {
        let [_, _, display] = self.board.paths();
        match path {
            p if p == display => Ok(AaPort::new(self.sim.display())),
            _ => Err("keyboard disconnected".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_simulated_keyboard_is_the_ak980_pro_on_firmware_769() {
        let board = SimBoard::new("aa769", "").unwrap();
        let found = kb_core::classify(&board.interfaces(), &[], |i| board.report_descriptor_at(&i.path).ok());
        assert!(found.unknown.is_empty());
        assert_eq!(found.keyboards.len(), 1);
        let k = &found.keyboards[0];
        assert_eq!(k.protocol(), kb_devices::Protocol::AjazzAa);
        assert_eq!((k.mode.pid, k.firmware), (0x8039, Some(0x0301)));
        assert_eq!(k.record_id(), "ajazz-ak980-pro.aa");
        assert_eq!(k.command.as_ref().map(|c| c.path.as_str()), Some(COMMAND));
        assert_eq!(k.display.as_ref().map(|c| c.path.as_str()), Some(DISPLAY));
        assert!(board.command_port(DISPLAY).is_err() && board.display_port(COMMAND).is_err());
    }

    #[test]
    fn aa8802_is_the_ak980_v2_pro_of_issue_221() {
        let board = SimBoard::new("aa8802", "").unwrap();
        let found = kb_core::classify(&board.interfaces(), &[], |i| board.report_descriptor_at(&i.path).ok());
        assert!(found.unknown.is_empty());
        assert_eq!(found.keyboards.len(), 1);
        let k = &found.keyboards[0];
        assert_eq!((k.model.id.as_str(), k.protocol()), ("ajazz-ak980-v2-pro", kb_devices::Protocol::AjazzAa));
        assert_eq!((k.mode.pid, k.firmware), (0x8802, Some(0x0129)));
        assert_eq!(k.product.as_deref(), Some("AJAZZ AK980 V2 PRO"));
        assert_eq!(k.record_id(), "ajazz-ak980-v2-pro.aa");
        assert_eq!(k.command.as_ref().map(|c| c.path.as_str()), Some(V2_PRO_COMMAND));
        assert_eq!(k.display.as_ref().map(|c| c.path.as_str()), Some(V2_PRO_DISPLAY));
        assert_eq!(board.usb(), UsbIdentity { pid: 0x8802, release: 0x0129 });
        // Its screen collection is #221's, not 769's; both have the "AA" layout.
        let ff67 = board.report_descriptor_at(V2_PRO_DISPLAY).unwrap();
        assert_ne!(ff67, hex(FF67));
        assert!(kb_core::shape::is_aa_display_shape(&ff67));
        // The other board's channels are not this one's.
        for path in [COMMAND, DISPLAY, KEYBOARD] {
            assert!(board.command_port(path).is_err() && board.display_port(path).is_err(), "{path}");
            assert!(board.report_descriptor_at(path).is_err(), "{path}");
        }
        assert!(board.command_port(V2_PRO_COMMAND).is_ok() && board.display_port(V2_PRO_DISPLAY).is_ok());
        // Its device information says the same.
        let info = board.sim().state().info_read();
        let i = kb_core::aa::DeviceInfo::parse(&info).unwrap();
        assert_eq!((i.pid, i.version, i.product), (0x8802, 0x0129, 14));
    }

    #[test]
    fn the_environment_names_the_keyboard() {
        assert!(SimBoard::from_vars(None, Some("insane".into())).is_none(), "no simulator asked for");
        assert!(SimBoard::from_vars(Some(" ".into()), None).is_none());
        let b = SimBoard::from_vars(Some("aa769".into()), Some("erased".into())).unwrap().unwrap();
        assert!(b.sim().state().per_key.iter().all(|&x| x == 0xFF));
        assert!(SimBoard::from_vars(Some("aa769".into()), Some("nope".into())).unwrap().is_err());
        let b = SimBoard::from_vars(Some(" aa8802 ".into()), Some("erased".into())).unwrap().unwrap();
        assert_eq!(b.usb().pid, 0x8802);
        assert!(b.sim().state().per_key.iter().all(|&x| x == 0xFF));
        // The real variables: not set where tests run.
        if std::env::var(ENV).is_err() {
            assert!(SimBoard::from_env().is_none());
        }
        // Not the installed app's identifier: its own folders and lock.
        assert_ne!(IDENTIFIER, "dev.keymotion");
        assert!(IDENTIFIER.starts_with("dev.keymotion."));
    }

    #[test]
    fn faults_are_named() {
        for board in ["aa769", "aa8802"] {
            assert!(SimBoard::new(board, "insane, erased,silent,color-unknown, booting").is_ok());
            assert!(SimBoard::new(board, "loud").is_err());
            assert!(SimBoard::new(board, "update-pending").is_err(), "no such field on 769");
            let b = SimBoard::new(board, "booting").unwrap();
            assert!(b.sim().state().booting_until.is_some());
        }
        assert!(SimBoard::new("ff13", "").is_err(), "only the \"AA\" boards");
        assert!(SimBoard::new("aa8803", "").is_err(), "no such board");
    }
}

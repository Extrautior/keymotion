//! The dial on the keyboard's 2.4 GHz receiver, watched without taking it
//! from anyone: Windows' raw input of the receiver's Dial collection.
//!
//! The receiver (USB `0C45:FEFE`, "AJAZZ AK980 PRO 2.4G") has, on its
//! interface `MI_02`, a top-level collection that Windows' HID parser calls
//! a System Multi-Axis Controller (usage page `0x01`, usage `0x0E`): the
//! same collection Windows' own radial controller support listens to. It
//! carries a relative Dial (usage `0x01:0x37`, −3600…+3600) and a button.
//!
//! * [`list_dial_devices`] only lists: `GetRawInputDeviceList` and each
//!   device's `RIDI_DEVICEINFO` (its vid, pid and top-level usage).
//! * [`DialObserver`] registers the collection with
//!   `RegisterRawInputDevices(usUsagePage 0x01, usUsage 0x0E,
//!   RIDEV_INPUTSINK)` on a message-only window and reads each `WM_INPUT`
//!   with `GetRawInputData`. No `RIDEV_NOLEGACY`, no capture, nothing
//!   consumed: the report still reaches Windows and every other program.
//!
//! The report's bit layout is not documented for this receiver, so no byte
//! offsets are assumed: `HidP_GetScaledUsageValue` reads the dial's signed
//! value and `HidP_GetUsages` the buttons, both from the report's
//! preparsed data (`RIDI_PREPARSEDDATA`), which is where Windows itself
//! finds them. Press and release are told apart by the button list
//! changing between reports.
//!
//! A `WM_INPUT` gives only usage counts for some keyboard collections, but
//! this is a HID device (`RIM_TYPEHID`), whose reports are byte arrays the
//! HID parser reads.
//!
//! Nothing here needs a driver, administrator rights, a hook or another
//! program's memory.

/// One thing the dial did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DialEvent {
    /// Turned by `delta` raw dial units: the sign is the direction, the
    /// size how far (Windows' radial controller uses 0–3600 for a full
    /// turn). A report with no movement carries a zero and gives no event.
    Rotate {
        delta: i32,
    },
    Press,
    Release,
}

/// What [`DialObserver`] calls for each event. It runs on the observer's own
/// thread, so it must be quick and may not wait for the observer to stop.
pub type DialHandler = Box<dyn Fn(&DialDevice, DialEvent) + Send>;

/// A HID collection that looks like the dial.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DialDevice {
    pub vid: u16,
    pub pid: u16,
    /// Windows' device interface path (e.g.
    /// `\\?\HID#VID_0C45&PID_FEFE&MI_02#…`); empty when Windows gives none.
    pub path: String,
}

/// What one report means, given the button state of the report before it:
/// a rotation when the dial value is not zero, and a press or release when
/// the button state changed. A report can carry both.
pub fn decode(prev_pressed: bool, dial: i32, pressed: bool) -> Vec<DialEvent> {
    let mut events = Vec::new();
    if dial != 0 {
        events.push(DialEvent::Rotate { delta: dial });
    }
    if pressed != prev_pressed {
        events.push(if pressed { DialEvent::Press } else { DialEvent::Release });
    }
    events
}

/// A report field's value as a signed number: two's complement sign
/// extension from its width in bits. The HID parser gives the scaled
/// (signed) value directly; this is for the rare report it cannot scale,
/// where only the raw bits are there.
fn sign_extend(raw: u32, bits: u16) -> i32 {
    let bits = bits.min(32);
    if bits == 0 {
        return 0;
    }
    let shift = 32 - bits;
    ((raw << shift) as i32) >> shift
}

/// Every device that has a dial collection now, whether or not anyone
/// watches it. Reads Windows' device list only: nothing is registered and
/// no report is touched.
pub fn list_dial_devices() -> Vec<DialDevice> {
    sys::list_dial_devices()
}

/// Watches the dial while it lives.
///
/// [`DialObserver::start`] puts a thread of its own behind a message-only
/// window and calls `on_event` for every rotation, press and release of a
/// device whose vid and pid are in `filter` (an empty filter takes every
/// dial device). Dropping the observer, or calling [`DialObserver::stop`],
/// unregisters the collection and joins the thread.
pub struct DialObserver(sys::Observer);

impl DialObserver {
    /// The callback runs on the observer's own thread, so it must not block
    /// for long; hand the event to something else if it does.
    pub fn start(filter: Vec<(u16, u16)>, on_event: DialHandler) -> Result<Self, String> {
        sys::Observer::start(filter, on_event).map(Self)
    }

    /// Stop watching: the window is closed, the collection unregistered and
    /// the thread joined.
    pub fn stop(self) {
        drop(self.0);
    }
}

#[cfg(windows)]
mod sys {
    use super::{decode, DialDevice, DialEvent, DialHandler};
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::rc::Rc;
    use std::sync::mpsc;
    use windows::core::w;
    use windows::Win32::Devices::HumanInterfaceDevice::{
        HidP_GetCaps, HidP_GetScaledUsageValue, HidP_GetUsageValue, HidP_GetUsages, HidP_GetValueCaps, HidP_Input,
        HidP_MaxUsageListLength, HIDP_CAPS, HIDP_STATUS_SUCCESS, HIDP_VALUE_CAPS, PHIDP_PREPARSED_DATA,
    };
    use windows::Win32::Foundation::{HANDLE, HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::Input::{
        GetRawInputData, GetRawInputDeviceInfoW, GetRawInputDeviceList, RegisterRawInputDevices, HRAWINPUT, RAWHID,
        RAWINPUT, RAWINPUTDEVICE, RAWINPUTDEVICELIST, RIDEV_INPUTSINK, RIDEV_REMOVE, RIDI_DEVICEINFO, RIDI_DEVICENAME,
        RIDI_PREPARSEDDATA, RID_DEVICE_INFO, RID_DEVICE_INFO_HID, RID_INPUT, RIM_TYPEHID,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, PostMessageW, PostQuitMessage,
        RegisterClassW, TranslateMessage, HWND_MESSAGE, MSG, WINDOW_STYLE, WM_CLOSE, WM_DESTROY, WM_INPUT, WNDCLASSW,
    };

    /// The callback, shared with the input handler (which must not hold a
    /// borrow of the state while it runs).
    type SharedHandler = Rc<dyn Fn(&DialDevice, DialEvent) + Send>;

    /// The dial collection's top-level usage: System Multi-Axis Controller.
    const USAGE_PAGE_DIAL: u16 = 0x01;
    const USAGE_DIAL_COLLECTION: u16 = 0x0E;
    /// The relative dial usage inside that collection.
    const USAGE_PAGE_GENERIC_DESKTOP: u16 = 0x01;
    const USAGE_DIAL: u16 = 0x37;
    /// The button collection: Button 1.
    const USAGE_PAGE_BUTTON: u16 = 0x09;
    const USAGE_BUTTON_1: u16 = 0x0001;
    /// At least this many button slots, whatever the parser reports.
    const MIN_USAGE_SLOTS: u32 = 8;
    /// `(UINT)-1`: the value Windows returns when a size or a call fails.
    const UINT_MAX: u32 = u32::MAX;

    /// A dial collection's preparsed data (kept alive for its HID calls) and
    /// the button state of the last report.
    struct Device {
        view: DialDevice,
        /// The preparsed data, in u64 storage for its alignment.
        preparsed: Vec<u64>,
        /// The dial field's width from the descriptor, for a report the
        /// parser cannot scale; `None` when the descriptor does not say.
        dial_bits: Option<u16>,
        pressed: bool,
    }

    struct State {
        /// (vid, pid) pairs to watch; empty means every dial device.
        filter: Vec<(u16, u16)>,
        on_event: SharedHandler,
        /// Each device seen, `None` when it is not a dial device we watch.
        /// Handles are process-wide and reused only after a device goes, so
        /// a stale entry only outlives its device.
        devices: HashMap<isize, Option<Device>>,
    }

    thread_local! {
        static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
    }

    /// The observer's thread and window.
    pub struct Observer {
        hwnd: isize,
        join: Option<std::thread::JoinHandle<()>>,
    }

    impl Observer {
        pub fn start(filter: Vec<(u16, u16)>, on_event: DialHandler) -> Result<Self, String> {
            let (ready_tx, ready_rx) = mpsc::channel::<Result<isize, String>>();
            let join = std::thread::Builder::new()
                .name("dial".into())
                .spawn(move || run(filter, on_event, ready_tx))
                .map_err(|e| format!("cannot start the dial thread: {e}"))?;
            match ready_rx.recv() {
                Ok(Ok(hwnd)) => Ok(Self { hwnd, join: Some(join) }),
                Ok(Err(e)) => {
                    // The thread cleans up after itself and ends.
                    let _ = join.join();
                    Err(e)
                }
                Err(_) => {
                    let _ = join.join();
                    Err("the dial thread stopped before it was ready".into())
                }
            }
        }
    }

    impl Drop for Observer {
        fn drop(&mut self) {
            if let Some(join) = self.join.take() {
                // The window's WM_CLOSE handler destroys it, which ends the
                // message loop below; a thread that already ended ignores it.
                // SAFETY: plain post to a window handle of this observer.
                let _ = unsafe {
                    PostMessageW(Some(HWND(self.hwnd as *mut core::ffi::c_void)), WM_CLOSE, WPARAM(0), LPARAM(0))
                };
                let _ = join.join();
            }
        }
    }

    /// The thread: a message-only window, the raw input registration, and
    /// the message loop that receives `WM_INPUT`.
    fn run(filter: Vec<(u16, u16)>, on_event: DialHandler, ready: mpsc::Sender<Result<isize, String>>) {
        // SAFETY: no arguments; a module handle of this process.
        let Ok(instance) = (unsafe { GetModuleHandleW(None) }) else {
            let _ = ready.send(Err("no module handle".into()));
            return;
        };
        let class = w!("KeymotionDialWindow");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(wnd_proc),
            hInstance: HINSTANCE(instance.0),
            lpszClassName: class,
            ..Default::default()
        };
        // A window class stays registered for the process, so after an
        // earlier observer this returns 0 (already there) and creating the
        // window below still uses this very procedure; a class that really
        // is missing makes that call fail instead.
        // SAFETY: a completed WNDCLASSW whose strings outlive the call.
        let _ = unsafe { RegisterClassW(&wc) };
        // A message-only window (parent HWND_MESSAGE) receives WM_INPUT
        // without appearing anywhere.
        // SAFETY: as above; no styles, size or menu.
        let hwnd = match unsafe {
            CreateWindowExW(
                Default::default(),
                class,
                w!(""),
                WINDOW_STYLE(0),
                0,
                0,
                0,
                0,
                Some(HWND_MESSAGE),
                None,
                Some(HINSTANCE(instance.0)),
                None,
            )
        } {
            Ok(hwnd) => hwnd,
            Err(e) => {
                let _ = ready.send(Err(format!("cannot create the dial window: {e}")));
                return;
            }
        };
        STATE.set(Some(State { filter, on_event: Rc::from(on_event), devices: HashMap::new() }));
        // RIDEV_INPUTSINK delivers the reports even while another window is
        // in front; nothing is captured and no legacy message is
        // suppressed (no RIDEV_NOLEGACY).
        let device = RAWINPUTDEVICE {
            usUsagePage: USAGE_PAGE_DIAL,
            usUsage: USAGE_DIAL_COLLECTION,
            dwFlags: RIDEV_INPUTSINK,
            hwndTarget: hwnd,
        };
        // SAFETY: one valid descriptor; the window above belongs to this thread.
        if unsafe { RegisterRawInputDevices(&[device], size_of::<RAWINPUTDEVICE>() as u32) }.is_err() {
            let _ = ready.send(Err("no dial collection to watch".into()));
            // SAFETY: the window was created on this thread and is not used
            // after this.
            let _ = unsafe { DestroyWindow(hwnd) };
            STATE.set(None);
            return;
        }
        let _ = ready.send(Ok(hwnd.0 as isize));
        let mut msg = MSG::default();
        // SAFETY: a valid MSG to fill; the loop ends on WM_QUIT (0) or an
        // error (-1).
        while unsafe { GetMessageW(&mut msg, None, 0, 0) }.0 > 0 {
            // SAFETY: the message GetMessageW just filled.
            unsafe {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        // Take the registration away again: no report reaches a window that
        // is gone (RIDEV_REMOVE wants a null target).
        let remove = RAWINPUTDEVICE {
            usUsagePage: USAGE_PAGE_DIAL,
            usUsage: USAGE_DIAL_COLLECTION,
            dwFlags: RIDEV_REMOVE,
            hwndTarget: HWND::default(),
        };
        // SAFETY: one valid descriptor.
        let _ = unsafe { RegisterRawInputDevices(&[remove], size_of::<RAWINPUTDEVICE>() as u32) };
        // SAFETY: destroys it only if the WM_CLOSE handler has not already
        // (a failed call is expected then).
        let _ = unsafe { DestroyWindow(hwnd) };
        STATE.set(None);
    }

    /// The window's messages: reports, close, and nothing else we care for.
    unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        match msg {
            WM_INPUT => {
                on_input(lparam);
                // The default handling frees the report buffer Windows
                // prepared for this message.
                unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
            }
            WM_CLOSE => {
                // SAFETY: destroys the window, which posts WM_DESTROY.
                let _ = unsafe { DestroyWindow(hwnd) };
                LRESULT(0)
            }
            WM_DESTROY => {
                // SAFETY: no arguments; ends the thread's message loop.
                unsafe { PostQuitMessage(0) };
                LRESULT(0)
            }
            // SAFETY: the default handling for everything else.
            _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
        }
    }

    /// One `WM_INPUT`: the raw report, decoded per watched device.
    fn on_input(lparam: LPARAM) {
        let hraw = HRAWINPUT(lparam.0 as *mut core::ffi::c_void);
        let header_size = size_of::<windows::Win32::UI::Input::RAWINPUTHEADER>() as u32;
        let mut size = 0u32;
        // SAFETY: a size query with no buffer.
        if unsafe { GetRawInputData(hraw, RID_INPUT, None, &mut size, header_size) } == UINT_MAX || size == 0 {
            return;
        }
        // u64 storage keeps the RAWINPUT 8-byte aligned, as its handles want.
        let mut buf = vec![0u64; (size as usize).div_ceil(8)];
        let mut got = size;
        // SAFETY: the buffer holds `size` bytes, as the size query asked.
        let n = unsafe { GetRawInputData(hraw, RID_INPUT, Some(buf.as_mut_ptr().cast()), &mut got, header_size) };
        if n == UINT_MAX || n == 0 {
            return;
        }
        let raw = buf.as_ptr().cast::<RAWINPUT>();
        // SAFETY: Windows filled a RAWINPUT into `buf`, which is aligned and
        // outlives every use below.
        let (kind, hdevice) = unsafe { ((*raw).header.dwType, (*raw).header.hDevice) };
        if kind != RIM_TYPEHID.0 {
            return;
        }
        // SAFETY: the header says the union holds the HID part.
        let hid = unsafe { (*raw).data.hid };
        let report_size = hid.dwSizeHid as usize;
        let reports = hid.dwCount as usize;
        let Some(len) = report_size.checked_mul(reports) else { return };
        if report_size == 0 || len == 0 {
            return;
        }
        // The report bytes follow the two counts of RAWHID.
        let offset = std::mem::offset_of!(RAWINPUT, data) + std::mem::offset_of!(RAWHID, bRawData);
        if offset + len > n as usize || offset + len > buf.len() * 8 {
            return;
        }
        let base = buf.as_mut_ptr().cast::<u8>();
        // SAFETY: the bytes lie inside `buf`, which is not read or written
        // otherwise while the slice lives.
        let bytes = unsafe { std::slice::from_raw_parts_mut(base.add(offset), len) };

        let decoded = STATE.with_borrow_mut(|state| {
            let state = state.as_mut()?;
            let key = hdevice.0 as isize;
            let on_event = state.on_event.clone();
            if !state.devices.contains_key(&key) {
                let device = device_of(hdevice, &state.filter);
                state.devices.insert(key, device);
            }
            let device = state.devices.get_mut(&key)?.as_mut()?;
            let mut events = Vec::new();
            for report in bytes.chunks_exact_mut(report_size) {
                events.extend(decode_report(device, report));
            }
            (!events.is_empty()).then(|| (device.view.clone(), events, on_event))
        });
        if let Some((view, events, on_event)) = decoded {
            for event in events {
                on_event(&view, event);
            }
        }
    }

    /// The report's events for a device, updating its button state.
    fn decode_report(device: &mut Device, report: &mut [u8]) -> Vec<DialEvent> {
        let preparsed = PHIDP_PREPARSED_DATA(device.preparsed.as_ptr() as isize);
        let dial = dial_value(preparsed, device.dial_bits, report);
        let pressed = button_pressed(preparsed, report).unwrap_or(device.pressed);
        let events = decode(device.pressed, dial, pressed);
        device.pressed = pressed;
        events
    }

    /// The relative dial value (positive is one direction, negative the
    /// other); 0 when the parser finds no value.
    fn dial_value(preparsed: PHIDP_PREPARSED_DATA, bits: Option<u16>, report: &[u8]) -> i32 {
        let mut value = 0i32;
        // SAFETY: the preparsed data and the report come from Windows for
        // this device; the out pointer is valid.
        let scaled = unsafe {
            HidP_GetScaledUsageValue(
                HidP_Input,
                USAGE_PAGE_GENERIC_DESKTOP,
                None,
                USAGE_DIAL,
                &mut value,
                preparsed,
                report,
            )
        };
        if scaled == HIDP_STATUS_SUCCESS {
            return value;
        }
        // A value the parser cannot scale (outside the logical range, or a
        // broken physical one): the raw bits, sign-extended by the width
        // the descriptor gave. Without that width there is no safe reading.
        let mut raw = 0u32;
        // SAFETY: as above.
        let got = unsafe {
            HidP_GetUsageValue(HidP_Input, USAGE_PAGE_GENERIC_DESKTOP, None, USAGE_DIAL, &mut raw, preparsed, report)
        };
        match (got == HIDP_STATUS_SUCCESS, bits) {
            (true, Some(bits)) => super::sign_extend(raw, bits),
            _ => 0,
        }
    }

    /// The width in bits of the dial usage, from the descriptor's value
    /// caps; `None` when the caps cannot be read.
    fn dial_bits(preparsed: PHIDP_PREPARSED_DATA) -> Option<u16> {
        let mut caps = HIDP_CAPS::default();
        // SAFETY: preparsed data of this device.
        if unsafe { HidP_GetCaps(preparsed, &mut caps) } != HIDP_STATUS_SUCCESS || caps.NumberInputValueCaps == 0 {
            return None;
        }
        let mut values = vec![HIDP_VALUE_CAPS::default(); usize::from(caps.NumberInputValueCaps)];
        let mut count = caps.NumberInputValueCaps;
        // SAFETY: the array holds `count` entries, as the caps said.
        if unsafe { HidP_GetValueCaps(HidP_Input, values.as_mut_ptr(), &mut count, preparsed) } != HIDP_STATUS_SUCCESS {
            return None;
        }
        values.iter().take(usize::from(count)).find_map(|cap| {
            // SAFETY: IsRange says which half of the union names the usage.
            let usage = unsafe {
                if cap.IsRange {
                    cap.Anonymous.Range.UsageMin
                } else {
                    cap.Anonymous.NotRange.Usage
                }
            };
            (cap.UsagePage == USAGE_PAGE_GENERIC_DESKTOP && usage == USAGE_DIAL).then_some(cap.BitSize)
        })
    }

    /// Whether Button 1 is down in this report; `None` when the button list
    /// cannot be read (the previous state is then kept).
    fn button_pressed(preparsed: PHIDP_PREPARSED_DATA, report: &mut [u8]) -> Option<bool> {
        // SAFETY: preparsed data of this device.
        let max =
            unsafe { HidP_MaxUsageListLength(HidP_Input, Some(USAGE_PAGE_BUTTON), preparsed) }.max(MIN_USAGE_SLOTS);
        let mut usages = vec![0u16; max as usize];
        let mut count = max;
        // SAFETY: the list has room for `max` usages, as the parser says.
        let status = unsafe {
            HidP_GetUsages(HidP_Input, USAGE_PAGE_BUTTON, None, usages.as_mut_ptr(), &mut count, preparsed, report)
        };
        if status != HIDP_STATUS_SUCCESS {
            return None;
        }
        let used = (count as usize).min(usages.len());
        Some(usages[..used].contains(&USAGE_BUTTON_1))
    }

    /// The RID part of the device's HID information.
    fn hid_info(hdevice: HANDLE) -> Option<RID_DEVICE_INFO_HID> {
        let mut info = RID_DEVICE_INFO { cbSize: size_of::<RID_DEVICE_INFO>() as u32, ..Default::default() };
        let mut size = info.cbSize;
        // SAFETY: a valid out pointer with its size set.
        let got =
            unsafe { GetRawInputDeviceInfoW(Some(hdevice), RIDI_DEVICEINFO, Some((&raw mut info).cast()), &mut size) };
        if got == UINT_MAX || info.dwType != RIM_TYPEHID {
            return None;
        }
        // SAFETY: the type says the union holds the HID part.
        Some(unsafe { info.Anonymous.hid })
    }

    /// The device's interface path, e.g. `\\?\HID#VID_0C45&PID_FEFE&MI_02#…`.
    fn device_name(hdevice: HANDLE) -> Option<String> {
        let mut size = 0u32;
        // SAFETY: a size query with no buffer.
        if unsafe { GetRawInputDeviceInfoW(Some(hdevice), RIDI_DEVICENAME, None, &mut size) } == UINT_MAX || size == 0 {
            return None;
        }
        let mut buf = vec![0u16; size as usize];
        let mut got = size;
        // SAFETY: the buffer holds `size` UTF-16 code units, as asked.
        let n =
            unsafe { GetRawInputDeviceInfoW(Some(hdevice), RIDI_DEVICENAME, Some(buf.as_mut_ptr().cast()), &mut got) };
        if n == UINT_MAX {
            return None;
        }
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        Some(String::from_utf16_lossy(&buf[..end]))
    }

    /// The device's preparsed data, in u64 storage so it stays aligned for
    /// the HID parser calls.
    fn preparsed_data(hdevice: HANDLE) -> Option<Vec<u64>> {
        let mut size = 0u32;
        // SAFETY: a size query with no buffer.
        if unsafe { GetRawInputDeviceInfoW(Some(hdevice), RIDI_PREPARSEDDATA, None, &mut size) } == UINT_MAX
            || size == 0
        {
            return None;
        }
        let mut buf = vec![0u64; (size as usize).div_ceil(8)];
        let mut got = size;
        // SAFETY: the buffer holds `size` bytes, as asked.
        let n = unsafe {
            GetRawInputDeviceInfoW(Some(hdevice), RIDI_PREPARSEDDATA, Some(buf.as_mut_ptr().cast()), &mut got)
        };
        (n != UINT_MAX && got != 0).then_some(buf)
    }

    /// The watched dial device behind a raw input handle, unless it is
    /// another kind of device or outside `filter`.
    fn device_of(hdevice: HANDLE, filter: &[(u16, u16)]) -> Option<Device> {
        let hid = hid_info(hdevice)?;
        if hid.usUsagePage != USAGE_PAGE_DIAL || hid.usUsage != USAGE_DIAL_COLLECTION {
            return None;
        }
        if !filter.is_empty()
            && !filter.iter().any(|&(vid, pid)| u32::from(vid) == hid.dwVendorId && u32::from(pid) == hid.dwProductId)
        {
            return None;
        }
        let preparsed = preparsed_data(hdevice)?;
        let preparsed_ptr = PHIDP_PREPARSED_DATA(preparsed.as_ptr() as isize);
        Some(Device {
            view: DialDevice {
                vid: u16::try_from(hid.dwVendorId).unwrap_or(0),
                pid: u16::try_from(hid.dwProductId).unwrap_or(0),
                path: device_name(hdevice).unwrap_or_default(),
            },
            dial_bits: dial_bits(preparsed_ptr),
            preparsed,
            pressed: false,
        })
    }

    pub fn list_dial_devices() -> Vec<DialDevice> {
        let unit = size_of::<RAWINPUTDEVICELIST>() as u32;
        let mut count = 0u32;
        // SAFETY: a size query with no list.
        if unsafe { GetRawInputDeviceList(None, &mut count, unit) } == UINT_MAX || count == 0 {
            return Vec::new();
        }
        let mut list = vec![RAWINPUTDEVICELIST::default(); count as usize];
        // SAFETY: the list holds `count` entries.
        let got = unsafe { GetRawInputDeviceList(Some(list.as_mut_ptr()), &mut count, unit) };
        if got == UINT_MAX {
            return Vec::new();
        }
        list.truncate((count as usize).min(list.len()));
        list.into_iter().filter(|d| d.dwType == RIM_TYPEHID).filter_map(|d| dial_device(d.hDevice)).collect()
    }

    /// A listed HID entry as a dial device, when its top-level usage is the
    /// dial collection's.
    fn dial_device(hdevice: HANDLE) -> Option<DialDevice> {
        let hid = hid_info(hdevice)?;
        (hid.usUsagePage == USAGE_PAGE_DIAL && hid.usUsage == USAGE_DIAL_COLLECTION).then(|| DialDevice {
            vid: u16::try_from(hid.dwVendorId).unwrap_or(0),
            pid: u16::try_from(hid.dwProductId).unwrap_or(0),
            path: device_name(hdevice).unwrap_or_default(),
        })
    }
}

#[cfg(not(windows))]
mod sys {
    use super::DialDevice;

    pub struct Observer;

    impl Observer {
        pub fn start(_filter: Vec<(u16, u16)>, _on_event: super::DialHandler) -> Result<Self, String> {
            Err("the keyboard's dial is only watched on Windows".into())
        }
    }

    pub fn list_dial_devices() -> Vec<DialDevice> {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_still_report_gives_nothing() {
        assert_eq!(decode(false, 0, false), vec![]);
        assert_eq!(decode(true, 0, true), vec![]);
    }

    #[test]
    fn rotation_keeps_its_sign() {
        assert_eq!(decode(false, 120, false), vec![DialEvent::Rotate { delta: 120 }]);
        assert_eq!(decode(false, -3600, false), vec![DialEvent::Rotate { delta: -3600 }]);
        assert_eq!(decode(true, 5, true), vec![DialEvent::Rotate { delta: 5 }], "no button change");
    }

    #[test]
    fn the_button_reports_its_changes_only() {
        assert_eq!(decode(false, 0, true), vec![DialEvent::Press]);
        assert_eq!(decode(true, 0, false), vec![DialEvent::Release]);
        assert_eq!(decode(true, 0, true), vec![]);
        assert_eq!(decode(false, 0, false), vec![]);
    }

    #[test]
    fn a_field_reads_as_a_signed_number() {
        // The dial's 15-bit field, as the parser's raw value gives it.
        assert_eq!(sign_extend(0x0000_0000, 15), 0);
        assert_eq!(sign_extend(100, 15), 100);
        assert_eq!(sign_extend(1800, 15), 1800);
        assert_eq!(sign_extend(0x7F9C, 15), -100);
        assert_eq!(sign_extend(0x7FFF, 15), -1);
        assert_eq!(sign_extend(0x3FFF, 15), 16_383, "the largest 15-bit field value minus one");
        // Other widths, and width bounds that cannot shift by 32.
        assert_eq!(sign_extend(0xFFFF, 16), -1);
        assert_eq!(sign_extend(0x7F, 8), 127);
        assert_eq!(sign_extend(0x80, 8), -128);
        assert_eq!(sign_extend(0xFFFF_FFFF, 32), -1);
        assert_eq!(sign_extend(1, 0), 0, "no width, no value");
        assert_eq!(sign_extend(0xFFFF_FFFF, 40), -1, "wider than 32 is 32");
    }

    #[test]
    fn one_report_can_carry_both() {
        assert_eq!(decode(false, -17, true), vec![DialEvent::Rotate { delta: -17 }, DialEvent::Press]);
        assert_eq!(decode(true, 40, false), vec![DialEvent::Rotate { delta: 40 }, DialEvent::Release]);
    }

    /// By hand, with the receiver plugged in: `cargo test -p kb-winsys --
    /// --ignored --nocapture list_dial_devices`. Reads only.
    #[cfg(windows)]
    #[test]
    #[ignore = "needs the AK980 receiver"]
    fn list_dial_devices_on_this_machine() {
        let devices = list_dial_devices();
        println!("{} dial device(s)", devices.len());
        for d in devices {
            println!("{:04X}:{:04X} | {}", d.vid, d.pid, d.path);
        }
    }
}

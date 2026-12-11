//! Each program's volume on the default speakers (Core Audio's audio
//! sessions), for a dial or a key that turns one program up or down.
//!
//! Windows gives every program that plays sound a "session" on an output
//! device, which is what the volume mixer shows: its own slider, its own
//! mute, on top of the speakers' volume. This module reads those sessions
//! from the default output (the multimedia role, as the taskbar's speaker
//! icon uses) and changes one program's slider:
//!
//! * `IMMDeviceEnumerator::GetDefaultAudioEndpoint(eRender, eMultimedia)`
//!   gives the device, `Activate` its `IAudioSessionManager2`.
//! * `GetSessionEnumerator` lists the sessions. Each is cast to
//!   `IAudioSessionControl2` for its process id and to `ISimpleAudioVolume`
//!   for its volume and mute. Windows' own system-sounds session is skipped
//!   (it has no program), and so are expired sessions.
//! * The program's file name comes from its id with
//!   `OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION)` and
//!   `QueryFullProcessImageNameW`: a metadata query only, no memory is read
//!   and the handle is closed at once.
//!
//! The speakers' own (endpoint) volume is never read or written here; that
//! belongs to the gauges in [`crate::Audio`].
//!
//! COM objects belong to the thread that made them, so every call starts
//! COM on its own thread and does its work there. Nothing is kept between
//! calls: a session comes and goes with the program.

use std::fmt;

/// One program's sound on the default speakers.
#[derive(Debug, Clone, PartialEq)]
pub struct AudioSessionInfo {
    /// The process id of the program the session belongs to.
    pub pid: u32,
    /// Executable file name in lowercase, e.g. `spotify.exe`; `None` when
    /// Windows does not give the program's path (a protected or elevated
    /// program, or a session from another user).
    pub exe: Option<String>,
    /// The name the program registered the session with Windows (often
    /// empty: most programs give none, and the volume mixer then shows the
    /// file name instead).
    pub display_name: String,
    /// 0–1, as the program's slider in the Windows volume mixer shows it.
    pub volume: f32,
    pub muted: bool,
    /// Playing sound now rather than silent (Windows'
    /// `AudioSessionStateActive`).
    pub active: bool,
}

/// Which session(s) a change is for. A program can have more than one
/// session at a time; all of them are changed together.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionTarget {
    /// The program's executable file name, in any case (`spotify.exe`).
    Exe(String),
    /// The program's process id.
    Pid(u32),
}

impl fmt::Display for SessionTarget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Exe(name) => write!(f, "{name}"),
            Self::Pid(pid) => write!(f, "pid {pid}"),
        }
    }
}

/// What one change did.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SessionChange {
    /// Sessions that matched the target and were changed.
    pub matched: usize,
    /// The resulting volume of the first match (0–1).
    pub volume: f32,
    /// The resulting mute state of the first match.
    pub muted: bool,
}

/// A level as Windows stores it: 0–1, and a value that is not a number
/// (from a broken driver) reads as silent rather than poisoning the slider.
pub fn clamp_level(level: f32) -> f32 {
    if level.is_finite() {
        level.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// `current` moved by `delta`, kept within 0–1. A delta that is not a
/// number leaves the level where it was.
pub fn shift_level(current: f32, delta: f32) -> f32 {
    if delta.is_finite() {
        clamp_level(clamp_level(current) + delta)
    } else {
        clamp_level(current)
    }
}

/// What the toggle-mute change does to sessions whose mute states are
/// `current`: mute them all when any is being heard, otherwise unmute them
/// all (so one press always has an audible effect). `None` without a
/// session.
pub fn mute_action(current: &[bool]) -> Option<bool> {
    (!current.is_empty()).then(|| current.iter().any(|muted| !muted))
}

/// Whether a session of `pid` with executable file name `exe` (lowercase,
/// as [`AudioSessionInfo::exe`] stores it) is a session of `target`.
pub fn matches(target: &SessionTarget, pid: u32, exe: Option<&str>) -> bool {
    match target {
        SessionTarget::Pid(wanted) => *wanted == pid,
        SessionTarget::Exe(name) => exe.is_some_and(|e| e.eq_ignore_ascii_case(name)),
    }
}

/// Every audio session on the default speakers, Windows' system sounds
/// left out. Read afresh; a program that is not playing sound still has a
/// session (inactive) and is listed.
pub fn list_sessions() -> Result<Vec<AudioSessionInfo>, String> {
    sys::list_sessions()
}

/// Turn every session of `target` up (or down) by `delta` (0.1 is ten
/// steps of a slider that goes 0–100). Nothing changes without a session:
/// the error says so.
pub fn adjust_volume(target: &SessionTarget, delta: f32) -> Result<SessionChange, String> {
    sys::adjust_volume(target, delta)
}

/// Set every session of `target` to `level` (0–1, clamped).
pub fn set_volume(target: &SessionTarget, level: f32) -> Result<SessionChange, String> {
    sys::set_volume(target, level)
}

/// Mute every session of `target`, or unmute them all when all are muted
/// already ([`mute_action`]).
pub fn toggle_mute(target: &SessionTarget) -> Result<SessionChange, String> {
    sys::toggle_mute(target)
}

#[cfg(windows)]
mod sys {
    use super::{clamp_level, matches, mute_action, shift_level, AudioSessionInfo, SessionChange, SessionTarget};
    use std::collections::HashMap;
    use windows::core::{Interface, PWSTR};
    use windows::Win32::Foundation::{CloseHandle, S_OK};
    use windows::Win32::Media::Audio::{
        eMultimedia, eRender, AudioSessionStateActive, AudioSessionStateExpired, AudioSessionStateInactive,
        IAudioSessionControl2, IAudioSessionEnumerator, IAudioSessionManager2, IMMDeviceEnumerator, ISimpleAudioVolume,
        MMDeviceEnumerator,
    };
    use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL};
    use windows::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    };

    /// A session with its interfaces, ready to be read or changed.
    struct Session {
        info: AudioSessionInfo,
        volume: ISimpleAudioVolume,
    }

    fn failed(e: &windows::core::Error) -> String {
        format!("Windows audio: {e}")
    }

    /// The executable file name of `pid` in lowercase, with a metadata-only
    /// handle that is closed at once.
    fn exe_of(pid: u32) -> Option<String> {
        if pid == 0 {
            return None;
        }
        // SAFETY: a metadata query on the process id; the handle is closed
        // below and no memory of the program is touched.
        let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
        let mut buf = vec![0u16; 32_768];
        let mut len = buf.len() as u32;
        // SAFETY: `buf` has room for `len` UTF-16 code units; the call only
        // writes the program's path there.
        let read = unsafe { QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len) };
        // SAFETY: the handle came from OpenProcess and is closed only here.
        let _ = unsafe { CloseHandle(handle) };
        read.ok()?;
        let path = String::from_utf16_lossy(&buf[..(len as usize).min(buf.len())]);
        Some(crate::foreground::file_name(&path).to_ascii_lowercase())
    }

    /// A string Windows allocated for us (`GetDisplayName`), freed here.
    fn take_string(p: PWSTR) -> String {
        if p.0.is_null() {
            return String::new();
        }
        // SAFETY: a NUL-terminated string Windows allocated with
        // CoTaskMemAlloc; it is freed once, below.
        let s = unsafe { p.to_string() }.unwrap_or_default();
        // SAFETY: pairs with the allocation above.
        unsafe { CoTaskMemFree(Some(p.0 as *const _)) };
        s.trim().to_string()
    }

    /// The sessions of the default speakers. Starts COM on this thread and
    /// releases everything again before returning.
    fn open_sessions() -> Result<Vec<Session>, String> {
        let _com = crate::sys::Com::start();
        // SAFETY: COM is started on this thread.
        let enumerator: IMMDeviceEnumerator =
            unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }.map_err(|e| failed(&e))?;
        // SAFETY: COM calls on live interfaces of this thread.
        let device = unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia) }.map_err(|e| failed(&e))?;
        // SAFETY: as above; no activation parameters.
        let manager: IAudioSessionManager2 = unsafe { device.Activate(CLSCTX_ALL, None) }.map_err(|e| failed(&e))?;
        // SAFETY: as above.
        let list: IAudioSessionEnumerator = unsafe { manager.GetSessionEnumerator() }.map_err(|e| failed(&e))?;
        // SAFETY: as above.
        let count = unsafe { list.GetCount() }.map_err(|e| failed(&e))?;
        let mut out = Vec::new();
        // One lookup per program, however many sessions it has.
        let mut exes: HashMap<u32, Option<String>> = HashMap::new();
        for i in 0..count {
            // A session can go away between the enumeration and this call;
            // it is simply not listed.
            // SAFETY: COM call on a live interface of this thread.
            let Ok(control) = (unsafe { list.GetSession(i) }) else { continue };
            // SAFETY: as above.
            let Ok(control2) = control.cast::<IAudioSessionControl2>() else { continue };
            // SAFETY: as above.
            let state = unsafe { control.GetState() }.unwrap_or(AudioSessionStateInactive);
            if state == AudioSessionStateExpired {
                continue;
            }
            // Windows' own sounds (the theme, notifications) have no
            // program to be turned up.
            // SAFETY: as above.
            if unsafe { control2.IsSystemSoundsSession() } == S_OK {
                continue;
            }
            // SAFETY: as above.
            let pid = unsafe { control2.GetProcessId() }.unwrap_or(0);
            // SAFETY: as above; a program that gave none leaves it empty.
            let display_name = unsafe { control.GetDisplayName() }.map(take_string).unwrap_or_default();
            let exe = exes.entry(pid).or_insert_with(|| exe_of(pid)).clone();
            // The session object behind the control also implements the
            // simple volume interface.
            // SAFETY: COM call on a live interface of this thread.
            let Ok(volume) = control.cast::<ISimpleAudioVolume>() else { continue };
            // SAFETY: as above.
            let level = unsafe { volume.GetMasterVolume() }.unwrap_or(0.0);
            // SAFETY: as above.
            let muted = unsafe { volume.GetMute() }.map(|m| m.as_bool()).unwrap_or(false);
            out.push(Session {
                info: AudioSessionInfo {
                    pid,
                    exe,
                    display_name,
                    volume: clamp_level(level),
                    muted,
                    active: state == AudioSessionStateActive,
                },
                volume,
            });
        }
        Ok(out)
    }

    /// The sessions of `target`, with an error that names it when there are
    /// none.
    fn matching<'a>(sessions: &'a [Session], target: &SessionTarget) -> Result<Vec<&'a Session>, String> {
        let hits: Vec<&Session> =
            sessions.iter().filter(|s| matches(target, s.info.pid, s.info.exe.as_deref())).collect();
        if hits.is_empty() {
            return Err(format!("no audio session for {target}"));
        }
        Ok(hits)
    }

    fn set_level(session: &Session, level: f32) -> Result<(), String> {
        // SAFETY: COM call on a live interface of this thread; a null event
        // context is the documented "no notification".
        unsafe { session.volume.SetMasterVolume(level, std::ptr::null()) }.map_err(|e| failed(&e))
    }

    fn set_muted(session: &Session, muted: bool) -> Result<(), String> {
        // SAFETY: COM call on a live interface of this thread; a null event
        // context is the documented "no notification".
        unsafe { session.volume.SetMute(muted, std::ptr::null()) }.map_err(|e| failed(&e))
    }

    pub fn list_sessions() -> Result<Vec<AudioSessionInfo>, String> {
        Ok(open_sessions()?.into_iter().map(|s| s.info).collect())
    }

    pub fn adjust_volume(target: &SessionTarget, delta: f32) -> Result<SessionChange, String> {
        let sessions = open_sessions()?;
        let hits = matching(&sessions, target)?;
        // The first match's level as it was before the change; the shift is
        // the same for every session.
        let first = hits[0].info.volume;
        let level = shift_level(first, delta);
        for s in &hits {
            set_level(s, shift_level(s.info.volume, delta))?;
        }
        Ok(SessionChange { matched: hits.len(), volume: level, muted: hits[0].info.muted })
    }

    pub fn set_volume(target: &SessionTarget, level: f32) -> Result<SessionChange, String> {
        let sessions = open_sessions()?;
        let hits = matching(&sessions, target)?;
        let level = clamp_level(level);
        for s in &hits {
            set_level(s, level)?;
        }
        Ok(SessionChange { matched: hits.len(), volume: level, muted: hits[0].info.muted })
    }

    pub fn toggle_mute(target: &SessionTarget) -> Result<SessionChange, String> {
        let sessions = open_sessions()?;
        let hits = matching(&sessions, target)?;
        let states: Vec<bool> = hits.iter().map(|s| s.info.muted).collect();
        // `hits` is not empty, so the decision always has an answer.
        let muted = mute_action(&states).unwrap_or(true);
        for s in &hits {
            set_muted(s, muted)?;
        }
        Ok(SessionChange { matched: hits.len(), volume: hits[0].info.volume, muted })
    }
}

#[cfg(not(windows))]
mod sys {
    use super::{AudioSessionInfo, SessionChange, SessionTarget};

    pub fn list_sessions() -> Result<Vec<AudioSessionInfo>, String> {
        Err("audio sessions are only read on Windows".into())
    }

    pub fn adjust_volume(_target: &SessionTarget, _delta: f32) -> Result<SessionChange, String> {
        Err("audio sessions are only changed on Windows".into())
    }

    pub fn set_volume(_target: &SessionTarget, _level: f32) -> Result<SessionChange, String> {
        Err("audio sessions are only changed on Windows".into())
    }

    pub fn toggle_mute(_target: &SessionTarget) -> Result<SessionChange, String> {
        Err("audio sessions are only changed on Windows".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_stay_between_zero_and_one() {
        assert_eq!(clamp_level(0.5), 0.5);
        assert_eq!(clamp_level(-1.0), 0.0);
        assert_eq!(clamp_level(3.0), 1.0);
        assert_eq!(clamp_level(f32::NAN), 0.0);
        assert_eq!(clamp_level(f32::INFINITY), 0.0, "not a number of any kind is silent");
    }

    #[test]
    fn a_delta_stops_at_the_ends() {
        assert_eq!(shift_level(0.5, 0.1), 0.5 + 0.1);
        assert_eq!(shift_level(0.95, 0.1), 1.0);
        assert_eq!(shift_level(0.05, -0.1), 0.0);
        assert_eq!(shift_level(-2.0, 0.1), 0.1, "a broken start is clamped first");
        assert_eq!(shift_level(0.4, f32::NAN), 0.4, "a broken delta changes nothing");
        assert_eq!(shift_level(0.4, f32::INFINITY), 0.4);
    }

    #[test]
    fn the_toggle_always_has_an_audible_effect() {
        // Some are heard: mute them all.
        assert_eq!(mute_action(&[true, false]), Some(true));
        assert_eq!(mute_action(&[false]), Some(true));
        // All are already muted: unmute.
        assert_eq!(mute_action(&[true, true]), Some(false));
        assert_eq!(mute_action(&[false, false]), Some(true));
        assert_eq!(mute_action(&[]), None);
    }

    #[test]
    fn targets_match_by_pid_or_file_name() {
        let spotify = SessionTarget::Exe("spotify.exe".into());
        assert!(matches(&spotify, 1234, Some("spotify.exe")));
        assert!(matches(&spotify, 1234, Some("Spotify.exe")), "any case");
        assert!(!matches(&spotify, 1234, Some("chrome.exe")));
        assert!(!matches(&spotify, 1234, None));
        // A file name never matches a pid, whatever the text.
        assert!(!matches(&spotify, 0, None));

        let pid = SessionTarget::Pid(4321);
        assert!(matches(&pid, 4321, Some("spotify.exe")));
        assert!(matches(&pid, 4321, None), "the program's path is not needed");
        assert!(!matches(&pid, 1234, Some("spotify.exe")));
    }

    #[test]
    fn the_error_names_the_target() {
        assert_eq!(SessionTarget::Exe("spotify.exe".into()).to_string(), "spotify.exe");
        assert_eq!(SessionTarget::Pid(4321).to_string(), "pid 4321");
    }

    /// By hand, with something playing: `cargo test -p kb-winsys --
    /// --ignored --nocapture list_audio_sessions`. Reads only.
    #[cfg(windows)]
    #[test]
    #[ignore = "needs audio playing"]
    fn list_audio_sessions_on_this_machine() {
        match list_sessions() {
            Ok(sessions) => {
                println!("{} audio session(s)", sessions.len());
                for s in sessions {
                    println!(
                        "pid {:>6} | {} | exe {:?} | volume {:.2} | muted {} | active {}",
                        s.pid, s.display_name, s.exe, s.volume, s.muted, s.active
                    );
                }
            }
            Err(e) => println!("no sessions: {e}"),
        }
    }
}

//! Keymotion desktop shell.
//!
//! This crate is deliberately thin: it wires Tauri commands and events to
//! the `kb-*` crates. All keyboard logic lives in those crates, and all
//! hardware access goes through the single device actor.

// The keyboard simulator is a development tool: a release build never has
// it (tools/sim-guard.test.mjs checks that no release script turns it on).
#[cfg(all(feature = "sim", not(debug_assertions)))]
compile_error!("the keyboard simulator (feature `sim`) is for debug builds only");

mod aa;
mod agent;
mod autoprofile;
mod backup;
mod calendar;
mod channel;
mod device;
mod diagnostics;
mod driver;
mod dto;
mod front;
mod games;
mod gauges;
mod handoff;
mod i18n;
mod ics;
mod lighting;
mod live;
mod logging;
mod lol;
pub mod migrate;
mod music;
mod notify;
mod now_playing;
mod official_driver;
mod pomodoro;
mod profiles;
mod receiver;
mod recur;
mod reminders;
mod screen_lib;
mod settings;
#[cfg(any(test, feature = "sim"))]
mod sim;
mod spectrum;
mod tray;
mod updates;
mod zones;

use agent::AgentHandle;
use backup::{BackupExported, BackupImported, BackupSection, BackupSummary, PendingImport};
use calendar::CalendarHandle;
use device::{DeviceHandle, Expected, LiveFrame, MirrorExpect, Request, ScreenWriteStep};
use diagnostics::{AppFolder, LastExport};
use dto::{
    AgentApp, AgentAppPlan, AgentConnectOutcome, AgentConnectPlan, AgentConnections, AgentDisconnectOutcome, AgentLook,
    AgentSettings, AgentsState, AutoProfileSettings, AutoProfileState, BackgroundSettings, CalendarSettings,
    CalendarState, Calibration, CalibrationInfo, ClockStatus, CrashNote, EffectInfo, EffectRequest, FlashWrite,
    GamesSettings, GamesState, GaugesSettings, GaugesState, IssueKind, KeyAssignment, KeyboardInfo,
    KeyboardSettingsState, KeymapCatalog, KeymapLayer, KeymapState, LedColor, LivePlan, LiveState, MacroInfo,
    MacrosState, MirrorHint, MusicSettings, MusicState, PomodoroSettings, PomodoroState, Reminder, ReminderSettings,
    ReminderState, ScreenItem, ScreenItemKind, ScreenState, SettingsReset, SongStop, ThemePreference, TrayTexts,
    UiEnvironment, UnsupportedKeyboard, UpdateMode, UpdateState, WindowsPage,
};
use games::GamesHandle;
use gauges::GaugesHandle;
use kb_core::color::{LedCalibration, GAMMA_MAX, GAMMA_MIN};
use live::LiveHandle;
use music::MusicHandle;
use now_playing::NowPlaying;
use pomodoro::{PomodoroAction, PomodoroHandle};
use profiles::{PartLoaded, ProfilePart, ProfileParts, ProfileSaved, ProfileStore, ProfilesState};
use reminders::RemindersHandle;
use screen_lib::ScreenLibrary;
use settings::KeyboardSettingsValues;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow};
use tray::Background;

/// Event asking the UI to confirm closing while changes are unsaved.
const EVENT_CLOSE_REQUESTED: &str = "close-requested";
/// If the UI does not acknowledge a close request in time (for example a
/// crashed webview), the window closes anyway so the app can always quit;
/// a flash write in progress is waited for first.
const CLOSE_ACK_TIMEOUT: Duration = Duration::from_secs(2);

/// Whether the UI holds changes that are not stored on the keyboard yet.
#[derive(Default)]
struct CloseGuard {
    unsaved: AtomicBool,
    acked: AtomicBool,
}

/// A flash write runs (closing asks first, as with unsaved changes).
pub(crate) fn flash_busy(app: &AppHandle) -> bool {
    app.try_state::<Arc<DeviceHandle>>().is_some_and(|d| d.flash.current().is_some())
}

/// The UI holds changes that are not on the keyboard yet.
pub(crate) fn unsaved_changes(app: &AppHandle) -> bool {
    app.try_state::<CloseGuard>().is_some_and(|g| g.unsaved.load(Ordering::SeqCst))
}

/// Closing would ask first: changes not on the keyboard, or a flash write.
fn close_needs_asking(app: &AppHandle) -> bool {
    unsaved_changes(app) || flash_busy(app)
}

/// "Update by itself" waits: closing would ask first, the focus timer
/// runs or is paused (its place in the sequence is not kept over a
/// restart), or a game session runs.
pub(crate) fn busy_for_update(app: &AppHandle) -> bool {
    close_needs_asking(app)
        || app
            .try_state::<Arc<PomodoroHandle>>()
            .and_then(|p| p.state().ok())
            .is_some_and(|s| s.status != dto::PomodoroStatus::Idle)
        || app.try_state::<Arc<GamesHandle>>().is_some_and(|g| g.in_session())
}

/// The official driver's copy of the factory animation: searched once per
/// run, on first ask (`None` until then).
#[derive(Default)]
struct DriverGif(Mutex<Option<Option<PathBuf>>>);

/// Search for the official driver's GIF (blocking; the first call reads
/// the program folders, later calls return the answer kept).
fn driver_gif(found: &DriverGif) -> Option<PathBuf> {
    let mut kept = found.0.lock().ok()?;
    if let Some(path) = kept.as_ref() {
        return path.clone();
    }
    use kb_protocol::sonix::screen::{HEIGHT, WIDTH};
    let started = Instant::now();
    let path = official_driver::find_factory_gif(&official_driver::search_roots(), WIDTH as u16, HEIGHT as u16);
    tracing::info!(found = path.is_some(), ms = started.elapsed().as_millis() as u64, "official driver searched");
    *kept = Some(path.clone());
    path
}

type Device<'a> = State<'a, Arc<DeviceHandle>>;
type Library<'a> = State<'a, Arc<Mutex<ScreenLibrary>>>;
type Live<'a> = State<'a, Arc<LiveHandle>>;
type Pomodoro<'a> = State<'a, Arc<PomodoroHandle>>;
type Gauges<'a> = State<'a, Arc<GaugesHandle>>;
type Music<'a> = State<'a, Arc<MusicHandle>>;
type Calendar<'a> = State<'a, Arc<CalendarHandle>>;
type Reminders<'a> = State<'a, Arc<RemindersHandle>>;
type Profiles<'a> = State<'a, Arc<Mutex<ProfileStore>>>;
type Agents<'a> = State<'a, Arc<AgentHandle>>;

fn lock_library(lib: &Mutex<ScreenLibrary>) -> Result<std::sync::MutexGuard<'_, ScreenLibrary>, String> {
    lib.lock().map_err(|_| "screen library unavailable".to_string())
}

/// The screen library and what the GIF page of the keyboard with this
/// record id (`KeyboardInfo.recordId`) shows.
#[tauri::command]
fn screen_state(library: Library<'_>, record_id: String) -> Result<ScreenState, String> {
    Ok(lock_library(&library)?.state(&record_id))
}

/// Store an animation the UI prepared. The body is the blob (header +
/// RGB565 frames, kb-protocol `screen::blob`); headers `x-name` (URI
/// encoded) and `x-kind` (`image` | `animation` | `keymotion`, the app's own
/// start-up animation, one per library). Everything is validated
/// again here: the UI is not trusted with the keyboard's format.
#[tauri::command]
fn screen_add(library: Library<'_>, request: tauri::ipc::Request<'_>) -> Result<ScreenItem, String> {
    let tauri::ipc::InvokeBody::Raw(data) = request.body() else {
        return Err("expected binary data".into());
    };
    let anim = kb_protocol::sonix::screen::from_blob(data).map_err(|e| e.to_string())?;
    let header = |name: &str| request.headers().get(name).and_then(|v| v.to_str().ok()).unwrap_or("");
    let name = percent_decode(header("x-name"));
    let kind = match header("x-kind") {
        "animation" => ScreenItemKind::Animation,
        "keymotion" => ScreenItemKind::Keymotion,
        _ if anim.frames().len() > 1 => ScreenItemKind::Animation,
        _ => ScreenItemKind::Image,
    };
    tracing::debug!(frames = anim.frames().len(), %name, "ipc: screen_add");
    lock_library(&library)?.add(&name, kind, &anim).map_err(|e| e.to_string())
}

/// Decode `%XX` escapes (the UI sends names with `encodeURIComponent`).
fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Some(v) = std::str::from_utf8(&b[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok()) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Stored data of a library item (header + frames), at most `frames`
/// frames, as raw bytes for previews.
#[tauri::command]
fn screen_data(library: Library<'_>, id: String, frames: Option<u32>) -> Result<tauri::ipc::Response, String> {
    let mut data = lock_library(&library)?.data(&id)?;
    if let Some(n) = frames {
        use kb_protocol::sonix::screen::{FRAME_BYTES, HEADER_LEN};
        data.truncate(HEADER_LEN + n.max(1) as usize * FRAME_BYTES);
    }
    Ok(tauri::ipc::Response::new(data))
}

#[tauri::command]
fn screen_rename(library: Library<'_>, record_id: String, id: String, name: String) -> Result<ScreenState, String> {
    let mut lib = lock_library(&library)?;
    lib.rename(&id, &name).map_err(|e| e.to_string())?;
    Ok(lib.state(&record_id))
}

#[tauri::command]
fn screen_remove(library: Library<'_>, record_id: String, id: String) -> Result<ScreenState, String> {
    let mut lib = lock_library(&library)?;
    lib.remove(&id).map_err(|e| e.to_string())?;
    Ok(lib.state(&record_id))
}

/// Upload a library item to the USB keyboard's GIF page (flash write, up
/// to ~5 minutes; `screen-upload-progress` events report the pages).
#[tauri::command]
async fn screen_upload(
    device: Device<'_>,
    library: Library<'_>,
    live: Live<'_>,
    record_id: String,
    id: String,
) -> Result<ScreenState, String> {
    tracing::debug!(%id, "ipc: screen_upload");
    // The keyboard it goes to may lose its clock page with it (the first
    // upload to an "AA" keyboard; never "04 xx"): the upload is refused
    // before anything is written until the user said yes (`screen_journal`,
    // on the path every upload takes).
    let anim = lock_library(&library)?.animation(&id)?;
    let handle = device.inner().clone();
    let (result, id) = tauri::async_runtime::spawn_blocking(move || (handle.upload_screen(id.clone(), anim), id))
        .await
        .map_err(|e| e.to_string())?;
    let mut lib = lock_library(&library)?;
    let record = result.record_id.clone().unwrap_or(record_id.clone());
    match &result.error {
        None => lib.uploaded(&record, &id).map_err(|e| e.to_string())?,
        Some(_) if result.flash_written => {
            lib.count_upload(true);
            if let Err(e) = lib.save() {
                tracing::warn!("upload count not saved: {e}");
            }
        }
        Some(_) => {}
    }
    let state = lib.state(&record_id);
    drop(lib);
    // The upload used the live budget.
    live.changed();
    match result.error {
        None => Ok(state),
        Some(e) => Err(e),
    }
}

/// Refused upload: the keyboard's clock page would go, and the user was not
/// asked (`screen_ack_clock_page`).
const ERR_CLOCK_PAGE: &str = "screen upload would replace the keyboard's clock page; not acknowledged";

/// Stop the screen upload of library item `id` (what `screen_upload` was
/// given), and no other. Running: an "AA" keyboard stops before its next
/// part, and its screen stays incomplete until the next upload ("04 xx"
/// keyboards cannot stop and finish); the upload's call then fails with
/// "screen upload cancelled after N of M parts". Still waiting its turn: it
/// does not start, and fails with "screen upload cancelled before it
/// started". Returns whether there was such an upload.
#[tauri::command]
fn screen_upload_cancel(device: Device<'_>, id: String) -> bool {
    tracing::debug!(%id, "ipc: screen_upload_cancel");
    device.cancel_upload(&id)
}

/// The user said yes to losing the clock page of the keyboard with this
/// record id with the next upload (`ScreenState.clockPageAtRisk`, and the
/// live screen's `LiveState.clockAckNeeded`).
#[tauri::command]
fn screen_ack_clock_page(library: Library<'_>, live: Live<'_>, record_id: String) -> Result<ScreenState, String> {
    let state = {
        let mut lib = lock_library(&library)?;
        lib.ack_clock_page(&record_id).map_err(|e| e.to_string())?;
        lib.state(&record_id)
    };
    // A live card that waited for the answer may go now.
    live.changed();
    Ok(state)
}

/// The backups of "AA" keyboards in the data folder, oldest first: one
/// taken at the keyboard's first connection, one before every restore
/// (`matches`: of the keyboard on the cable, so restorable). Files only,
/// off the UI thread and without the device actor (busy for minutes during
/// a screen upload).
#[tauri::command]
async fn keyboard_backups(device: Device<'_>) -> Result<Vec<dto::KeyboardBackupInfo>, String> {
    let handle = device.inner().clone();
    tauri::async_runtime::spawn_blocking(move || handle.keyboard_backups()).await.map_err(|e| e.to_string())
}

/// Write a backup back to the "AA" keyboard on the cable (flash writes,
/// behind every check a save has). Keys the keyboard does not let the app
/// write keep the keyboard's entry (`kept`). `color` (`#rrggbb`) and
/// `rainbow`: the effect's colour, needed when the backup does not know it
/// and the effect differs (else the call fails with the "AA" driver's
/// "does not report its effect colour" error).
#[tauri::command]
async fn keyboard_backup_restore(
    device: Device<'_>,
    file: String,
    color: Option<String>,
    rainbow: Option<bool>,
) -> Result<dto::KeyboardRestoreResult, String> {
    tracing::debug!(%file, has_color = color.is_some(), "ipc: keyboard_backup_restore");
    let color = color.as_deref().map(dto::parse_hex).transpose()?.map(|c| (c, rainbow.unwrap_or(false)));
    let handle = device.inner().clone();
    // Behind a screen upload the restore waits its turn (minutes): it is
    // not reported as failed while it may still run.
    tauri::async_runtime::spawn_blocking(move || {
        handle.call_waiting(device::RESTORE_WAIT, |reply| Request::RestoreKeyboard { file, color, reply })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Whether AJAZZ's official driver left a copy of the factory animation on
/// this PC. The first call searches the program folders (off the UI
/// thread); the answer is kept for the run.
#[tauri::command]
async fn screen_find_driver_backup(found: State<'_, Arc<DriverGif>>) -> Result<bool, String> {
    let found = found.inner().clone();
    tauri::async_runtime::spawn_blocking(move || driver_gif(&found).is_some()).await.map_err(|e| e.to_string())
}

/// Back up the factory animation from the official driver's copy: kept as
/// the factory backup and added to the library as the factory item.
#[tauri::command]
async fn screen_backup_from_driver(
    found: State<'_, Arc<DriverGif>>,
    library: Library<'_>,
    live: Live<'_>,
    record_id: String,
) -> Result<ScreenState, String> {
    tracing::debug!("ipc: screen_backup_from_driver");
    let found = found.inner().clone();
    let (gif, anim) = tauri::async_runtime::spawn_blocking(move || {
        let path = driver_gif(&found).ok_or("no official driver copy found")?;
        let gif = std::fs::read(&path).map_err(|e| e.to_string())?;
        let anim = screen_lib::factory_animation(&gif)?;
        Ok::<_, String>((gif, anim))
    })
    .await
    .map_err(|e| e.to_string())??;
    let state = {
        let mut lib = lock_library(&library)?;
        lib.store_factory(&gif, &anim)?;
        lib.state(&record_id)
    };
    // The live mode no longer needs to ask about the factory animation.
    live.changed();
    Ok(state)
}

/// The flash write in progress, if any (`flash-write` events follow it).
#[tauri::command]
fn flash_write_state(device: Device<'_>) -> Option<FlashWrite> {
    device.flash.current()
}

/// The text Windows shows if the user shuts down during a flash write, in
/// the UI language.
#[tauri::command]
fn set_write_reason(device: Device<'_>, reason: String) {
    device.flash.set_reason(&reason);
}

/// Live mode, budget and sources.
#[tauri::command]
fn live_state(live: Live<'_>) -> Result<LiveState, String> {
    live.state()
}

/// The user accepted, once, that live cards erase the factory animation
/// (there is no backup of it).
#[tauri::command]
fn live_ack_factory(live: Live<'_>) -> Result<LiveState, String> {
    tracing::debug!("ipc: live_ack_factory");
    live.ack_factory()
}

/// Change the live mode switch, the budget plan or a source switch (fields
/// left out stay as they are). `restore` with `enabled: false` puts back
/// what the GIF page showed before the live mode (a flash write).
#[tauri::command]
fn live_configure(
    live: Live<'_>,
    enabled: Option<bool>,
    plan: Option<LivePlan>,
    now_playing: Option<bool>,
    restore: Option<bool>,
    song_stop: Option<SongStop>,
) -> Result<LiveState, String> {
    tracing::debug!(?enabled, ?plan, ?now_playing, ?restore, ?song_stop, "ipc: live_configure");
    live.configure(enabled, plan, now_playing, restore, song_stop)
}

/// Do not send the waiting live card: the keyboard keeps its picture.
#[tauri::command]
fn live_drop_waiting(live: Live<'_>) -> Result<LiveState, String> {
    tracing::debug!("ipc: live_drop_waiting");
    live.drop_waiting()
}

/// Send the waiting live card now instead of waiting for the budget.
#[tauri::command]
fn live_send_now(live: Live<'_>) -> Result<LiveState, String> {
    tracing::debug!("ipc: live_send_now");
    live.send_now()
}

/// A finished live card from the UI: the blob as body (validated here),
/// headers `x-source` and `x-name` (URI encoded). It waits for the budget
/// and the cable; the newest card wins.
#[tauri::command]
fn live_submit(live: Live<'_>, request: tauri::ipc::Request<'_>) -> Result<LiveState, String> {
    let tauri::ipc::InvokeBody::Raw(data) = request.body() else {
        return Err("expected binary data".into());
    };
    let anim = kb_protocol::sonix::screen::from_blob(data).map_err(|e| e.to_string())?;
    let header = |name: &str| request.headers().get(name).and_then(|v| v.to_str().ok()).unwrap_or("");
    let source = header("x-source").to_string();
    if source.is_empty() || source.len() > 32 || !source.bytes().all(|b| b.is_ascii_lowercase() || b == b'-') {
        return Err("bad live source".into());
    }
    live.submit(anim, &source, &percent_decode(header("x-name")))
}

/// Cover art of the announced track (JPEG or PNG bytes).
#[tauri::command]
fn now_playing_cover(now_playing: State<'_, Arc<NowPlaying>>) -> Result<tauri::ipc::Response, String> {
    now_playing.cover().map(tauri::ipc::Response::new).ok_or_else(|| "no cover".to_string())
}

/// The AI agents: their settings, lights, log and the pipe.
#[tauri::command]
fn agents_state(agents: Agents<'_>) -> AgentsState {
    agents.state()
}

/// New agent settings from the page (saved). Unlike agents, the page may
/// change any of them.
#[tauri::command]
fn agents_save(agents: Agents<'_>, settings: AgentSettings) -> Result<AgentsState, String> {
    tracing::debug!(access = settings.enabled, "ipc: agents_save");
    agents.save(settings)
}

/// "Try on the keyboard": one look for a few seconds (works with access off).
#[tauri::command]
fn agents_try(agents: Agents<'_>, look: AgentLook, keys: Option<String>) -> Result<AgentsState, String> {
    tracing::debug!(effect = ?look.effect, "ipc: agents_try");
    agents.try_look(look, keys)
}

/// "Turn off every agent light".
#[tauri::command]
fn agents_clear_all(agents: Agents<'_>) -> AgentsState {
    tracing::debug!("ipc: agents_clear_all");
    agents.clear_all()
}

/// "Undo" on an entry of the agents' log: the settings it changed go back.
#[tauri::command]
fn agents_undo(agents: Agents<'_>, seq: u32) -> Result<AgentsState, String> {
    tracing::debug!(seq, "ipc: agents_undo");
    agents.undo(seq)
}

/// An agent's screen card, drawn by the page (`agent-card` event): the
/// picture as the body (validated here), header `x-card` its id. It goes to
/// the live mode like any card.
#[tauri::command]
fn agents_card_drawn(
    agents: Agents<'_>,
    live: Live<'_>,
    request: tauri::ipc::Request<'_>,
) -> Result<LiveState, String> {
    let tauri::ipc::InvokeBody::Raw(data) = request.body() else {
        return Err("expected binary data".into());
    };
    let anim = kb_protocol::sonix::screen::from_blob(data).map_err(|e| e.to_string())?;
    let id = request.headers().get("x-card").and_then(|v| v.to_str().ok()).unwrap_or("");
    agents.card_drawn(id, anim)?;
    live.state()
}

/// The page could not draw an agent's card (`error`, for the agent).
#[tauri::command]
fn agents_card_failed(agents: Agents<'_>, id: String, error: String) {
    tracing::debug!(%id, "ipc: agents_card_failed");
    agents.card_failed(&id, &error);
}

/// The page listens for `agent-card` and can draw agents' cards (`ready`
/// left out or `true`), or stops (`false`). Until it says so, `card` is
/// refused (`unsupported`, "open Keymotion's window once") and a long
/// task puts no card up; a page that reloads or whose window closes is not
/// ready until it says so again.
#[tauri::command]
fn agents_card_drawer_ready(agents: Agents<'_>, ready: Option<bool>) {
    tracing::debug!(?ready, "ipc: agents_card_drawer_ready");
    agents.card_drawer(ready.unwrap_or(true));
}

/// The page that drew agents' cards is gone (a reload, its window closed).
fn agents_drawer_gone(app: &AppHandle) {
    if let Some(agents) = app.try_state::<Arc<AgentHandle>>() {
        agents.card_drawer(false);
    }
}

/// Run an agents' setup step off the main thread (it reads and writes the
/// coding apps' files, and PATH).
async fn agents_blocking<T: Send + 'static>(
    agents: Agents<'_>,
    work: impl FnOnce(&AgentHandle) -> T + Send + 'static,
) -> Result<T, String> {
    let handle = agents.inner().clone();
    tauri::async_runtime::spawn_blocking(move || work(&handle)).await.map_err(|e| e.to_string())
}

/// Claude Code and Codex: on this computer, connected, waiting for approval
/// in Codex, too old; the keymotion-cli this copy comes with; PATH.
#[tauri::command]
async fn agents_connections(agents: Agents<'_>) -> Result<AgentConnections, String> {
    agents_blocking(agents, |a| a.connections()).await
}

/// What turning agent access on would add, where (`apps`: which coding
/// apps, default every one found). Nothing is written.
#[tauri::command]
async fn agents_connect_plan(agents: Agents<'_>, apps: Option<Vec<AgentApp>>) -> Result<AgentConnectPlan, String> {
    agents_blocking(agents, move |a| a.connect_plan(apps.as_deref())).await
}

/// The user approved the plan with `token`: the coding apps are connected,
/// the GitHub copy's `bin` folder goes on PATH, agent access goes on.
#[tauri::command]
async fn agents_connect(
    agents: Agents<'_>,
    token: String,
    apps: Option<Vec<AgentApp>>,
) -> Result<AgentConnectOutcome, String> {
    tracing::debug!("ipc: agents_connect");
    agents_blocking(agents, move |a| a.connect(&token, apps.as_deref())).await
}

/// What disconnecting a coding app would take away. Nothing is written.
#[tauri::command]
async fn agents_disconnect_plan(agents: Agents<'_>, app: AgentApp) -> Result<AgentAppPlan, String> {
    agents_blocking(agents, move |a| a.disconnect_plan(app)).await
}

/// Take Keymotion's hooks, skill and rule away from a coding app.
#[tauri::command]
async fn agents_disconnect(agents: Agents<'_>, app: AgentApp) -> Result<AgentDisconnectOutcome, String> {
    tracing::debug!(?app, "ipc: agents_disconnect");
    agents_blocking(agents, move |a| a.disconnect(app)).await
}

/// The Pomodoro timer.
#[tauri::command]
fn pomodoro_state(pomodoro: Pomodoro<'_>) -> Result<PomodoroState, String> {
    pomodoro.state()
}

/// Start, pause, skip or stop the Pomodoro.
#[tauri::command]
fn pomodoro_control(pomodoro: Pomodoro<'_>, action: PomodoroAction) -> Result<PomodoroState, String> {
    tracing::debug!(?action, "ipc: pomodoro_control");
    pomodoro.control(action)
}

/// New Pomodoro settings (saved).
#[tauri::command]
fn pomodoro_configure(pomodoro: Pomodoro<'_>, settings: PomodoroSettings) -> Result<PomodoroState, String> {
    tracing::debug!(?settings, "ipc: pomodoro_configure");
    pomodoro.configure(settings)
}

/// The calendars and the meetings ahead.
#[tauri::command]
fn calendar_state(calendar: Calendar<'_>) -> Result<CalendarState, String> {
    calendar.state()
}

/// New calendar settings (saved).
#[tauri::command]
fn calendar_configure(calendar: Calendar<'_>, settings: CalendarSettings) -> Result<CalendarState, String> {
    tracing::debug!(?settings, "ipc: calendar_configure");
    calendar.configure(settings)
}

/// Add a calendar by its published (secret) address. The address is not
/// logged.
#[tauri::command]
fn calendar_add(calendar: Calendar<'_>, url: String, name: String) -> Result<CalendarState, String> {
    tracing::debug!("ipc: calendar_add");
    calendar.add(&url, &name)
}

/// Rename, recolour, or turn a calendar on or off.
#[tauri::command]
fn calendar_update(
    calendar: Calendar<'_>,
    id: String,
    name: Option<String>,
    color: Option<[u8; 3]>,
    enabled: Option<bool>,
) -> Result<CalendarState, String> {
    tracing::debug!(%id, ?enabled, "ipc: calendar_update");
    calendar.update(&id, name, color, enabled)
}

#[tauri::command]
fn calendar_remove(calendar: Calendar<'_>, id: String) -> Result<CalendarState, String> {
    tracing::debug!(%id, "ipc: calendar_remove");
    calendar.remove(&id)
}

/// Read every calendar now.
#[tauri::command]
fn calendar_refresh(calendar: Calendar<'_>) -> Result<CalendarState, String> {
    calendar.refresh()
}

/// Blink the reminder key for a few seconds.
#[tauri::command]
fn calendar_try_reminder(calendar: Calendar<'_>) {
    calendar.try_reminder();
}

/// A card the UI just handed to the live mode is a try: send it now and
/// bring the own picture back after a minute.
#[tauri::command]
fn calendar_try_card(calendar: Calendar<'_>) {
    calendar.try_card();
}

/// The reminders and when each goes off next.
#[tauri::command]
fn reminders_state(reminders: Reminders<'_>) -> Result<ReminderState, String> {
    reminders.state()
}

/// New reminder settings (saved).
#[tauri::command]
fn reminders_configure(reminders: Reminders<'_>, settings: ReminderSettings) -> Result<ReminderState, String> {
    tracing::debug!(?settings, "ipc: reminders_configure");
    reminders.configure(settings)
}

/// Add a reminder (empty id) or change one.
#[tauri::command]
fn reminders_save(reminders: Reminders<'_>, reminder: Reminder) -> Result<ReminderState, String> {
    reminders.save_reminder(reminder)
}

#[tauri::command]
fn reminders_remove(reminders: Reminders<'_>, id: String) -> Result<ReminderState, String> {
    reminders.remove(&id)
}

/// "Dene": the reminder's wave on the keys (and the sound), now.
#[tauri::command]
fn reminders_try(reminders: Reminders<'_>, color: [u8; 3], sound: bool) {
    reminders.try_light(color, sound);
}

/// A card the UI just handed to the live mode is a try: send it now and
/// bring the own picture back after a minute.
#[tauri::command]
fn reminders_try_card(reminders: Reminders<'_>) {
    reminders.try_card();
}

/// The system gauges.
#[tauri::command]
fn gauges_state(gauges: Gauges<'_>) -> Result<GaugesState, String> {
    gauges.state()
}

/// New system gauges settings (saved).
#[tauri::command]
fn gauges_configure(app: AppHandle, gauges: Gauges<'_>, settings: GaugesSettings) -> Result<GaugesState, String> {
    tracing::debug!(?settings, "ipc: gauges_configure");
    let state = gauges.configure(settings)?;
    // The tray menu's tick follows.
    tray::refresh(&app);
    Ok(state)
}

/// The gauges page opened or closed: it gets readings (`gauges` events)
/// while open, even with the gauges off.
#[tauri::command]
fn gauges_watch(gauges: Gauges<'_>, on: bool) {
    gauges.watch(on);
}

/// Music mode.
#[tauri::command]
fn music_state(music: Music<'_>) -> Result<MusicState, String> {
    music.state()
}

/// New music mode settings (saved).
#[tauri::command]
fn music_configure(app: AppHandle, music: Music<'_>, settings: MusicSettings) -> Result<MusicState, String> {
    tracing::debug!(?settings, "ipc: music_configure");
    let state = music.configure(settings)?;
    // The tray menu's tick follows.
    tray::refresh(&app);
    Ok(state)
}

/// The music page opened or closed: it gets frames (`music` events) while
/// open, even with music mode off (the sound is read meanwhile).
#[tauri::command]
fn music_watch(music: Music<'_>, on: bool) {
    music.watch(on);
}

type Games<'a> = State<'a, Arc<GamesHandle>>;

/// The keyboard on the USB cable (the only connection that takes settings
/// and live frames).
pub(crate) fn usb_model(app: &AppHandle) -> Option<String> {
    let device = app.try_state::<Arc<DeviceHandle>>()?;
    let snap = device.snapshot.lock().ok()?;
    snap.keyboards
        .iter()
        .find(|k| k.connection == dto::Connection::Usb && k.has_command_channel)
        .map(|k| k.model_id.clone())
}

/// The model of the keyboard behind the 2.4 GHz receiver when no keyboard
/// is on the cable and it takes lighting effects (the one part of a profile
/// that can go over the air: receiver.rs).
pub(crate) fn wireless_model(app: &AppHandle) -> Option<String> {
    let device = app.try_state::<Arc<DeviceHandle>>()?;
    let snap = device.snapshot.lock().ok()?;
    if snap.keyboards.iter().any(|k| k.connection == dto::Connection::Usb) {
        return None;
    }
    snap.keyboards
        .iter()
        .find(|k| k.connection == dto::Connection::Dongle && k.features.contains(&dto::Feature::Lighting))
        .map(|k| k.model_id.clone())
}

/// The keyboard a profile switch writes to: on the cable, else behind the
/// receiver.
fn write_model(app: &AppHandle) -> Option<String> {
    usb_model(app).or_else(|| wireless_model(app))
}

/// What the per-app profiles need from the rest of the app.
struct AutoHost {
    app: AppHandle,
}

impl autoprofile::Host for AutoHost {
    fn profile(&self, id: &str) -> Option<profiles::Profile> {
        let store = self.app.try_state::<Arc<Mutex<ProfileStore>>>()?;
        let profile = lock_profiles(&store).ok()?.get(id)?;
        Some(profile)
    }

    fn keyboard(&self) -> Option<profiles::Profile> {
        let model = write_model(&self.app)?;
        let current = profile_current(&self.app, &model).ok()?;
        Some(profiles::Profile {
            id: String::new(),
            name: String::new(),
            created_ms: 0.0,
            updated_ms: 0.0,
            model_id: current.model_id,
            lighting: current.lighting,
            keymap: Some(current.keymap),
            macros: Some(current.macros),
            screen: None,
        })
    }

    fn per_key(&self, id: &str) -> Option<(Vec<profiles::LitKey>, u8)> {
        let model = usb_model(&self.app)?;
        let profile = self.profile(id)?;
        profile.fits(&model).then(|| profile.lighting.as_ref()?.per_key()).flatten()
    }

    fn leds(&self) -> Option<Vec<u8>> {
        let model = usb_model(&self.app)?;
        let m = kb_devices::catalogue().ok()?.iter().find(|m| m.id == model)?;
        Some(m.geometry.as_ref()?.keys.iter().map(|k| k.led).collect())
    }

    fn may_write(&self) -> bool {
        write_model(&self.app).is_some() && !close_needs_asking(&self.app)
    }

    fn write(&self, profile: &profiles::Profile) -> Result<u32, String> {
        let (model, wireless) = match usb_model(&self.app) {
            Some(m) => (m, false),
            None => (wireless_model(&self.app).ok_or("no keyboard on the USB cable or the 2.4 GHz receiver")?, true),
        };
        let device = self.app.state::<Arc<DeviceHandle>>().inner().clone();
        let mut writer = DeviceWriter { device: &device, config_dir: self.app.path().app_config_dir().ok() };
        let mut written = 0;
        let mut skipped = false;
        // Never the screen: that is a library upload, on the live budget.
        let parts = [ProfilePart::Lighting, ProfilePart::Keymap, ProfilePart::Macros];
        // Over the air only a lighting effect goes. A switch is all or
        // nothing: a profile whose key mapping, macros or per-key design
        // differ from the keyboard is not half-applied; it waits for the
        // cable (tried again on the next switch, not held).
        if wireless {
            let current = profile_current(&self.app, &model)?;
            if parts.iter().any(|&p| profile.has(p) && !profile.goes_wireless(p) && !profile.part_matches(p, &current))
            {
                return Err(profiles::ERR_NEEDS_CABLE.into());
            }
        }
        for part in parts {
            if !profile.has(part) {
                continue;
            }
            let current = profile_current(&self.app, &model)?;
            match profiles::load_part(profile, part, &current, &mut writer)? {
                PartLoaded::Written | PartLoaded::Kept => written += 1,
                PartLoaded::Same => {}
                PartLoaded::Skipped => skipped = true,
            }
        }
        tray::refresh(&self.app);
        // Said once (then held for this keyboard: autoprofile.rs).
        if skipped {
            return Err(profiles::ERR_MACROS_KEPT.into());
        }
        Ok(written)
    }

    fn on_cable(&self) -> Option<String> {
        write_model(&self.app)
    }

    fn game(&self, front: &kb_winsys::foreground::Front) -> Option<String> {
        self.app.try_state::<Arc<GamesHandle>>()?.game_of(front)
    }

    fn session(&self) -> Option<String> {
        self.app.try_state::<Arc<GamesHandle>>()?.session_key()
    }

    fn quiet(&self) -> bool {
        self.app.try_state::<Arc<GamesHandle>>().is_some_and(|g| g.quiet_now())
    }

    fn quiet_game(&self, game: &str) -> bool {
        self.app.try_state::<Arc<GamesHandle>>().is_some_and(|g| g.quiet_game(game))
    }
}

type Auto<'a> = State<'a, Arc<autoprofile::AutoProfiles>>;

/// Per-app profiles: the rules and what is in force.
#[tauri::command]
fn autoprofile_state(auto: Auto<'_>) -> Result<AutoProfileState, String> {
    auto.state()
}

#[tauri::command]
fn autoprofile_configure(auto: Auto<'_>, settings: AutoProfileSettings) -> Result<AutoProfileState, String> {
    tracing::debug!("ipc: autoprofile_configure");
    auto.configure(settings)
}

/// The game session: settings, the session that runs, games, history.
#[tauri::command]
fn games_state(games: Games<'_>) -> Result<GamesState, String> {
    games.state()
}

#[tauri::command]
fn games_configure(games: Games<'_>, settings: GamesSettings) -> Result<GamesState, String> {
    tracing::debug!("ipc: games_configure");
    games.configure(settings)
}

/// The user's word on a program: a game, not a game, or forget it (`null`).
#[tauri::command]
fn games_mark(games: Games<'_>, path: String, name: String, game: Option<bool>) -> Result<GamesState, String> {
    games.mark(path, name, game)
}

#[tauri::command]
fn games_clear_history(games: Games<'_>) -> Result<GamesState, String> {
    games.clear_history()
}

/// Show the game lights on the keyboard for a moment.
#[tauri::command]
fn games_try_lights(games: Games<'_>) -> Result<(), String> {
    games.try_lights()
}

/// Read the launchers' lists of games again.
#[tauri::command]
fn games_rescan(games: Games<'_>) {
    games.rescan();
}

/// Steam's picture of a game (JPEG bytes), for the start card.
#[tauri::command]
fn games_cover(app_id: u32) -> Result<tauri::ipc::Response, String> {
    GamesHandle::cover(app_id).map(tauri::ipc::Response::new).ok_or_else(|| "no cover".to_string())
}

/// League of Legends lights for the page's drawing: every frame of a scene
/// (`lol::PREVIEW_STEP_MS` apart) on keyboard model `model_id`.
#[tauri::command]
fn games_lol_preview(
    model_id: String,
    settings: GamesSettings,
    scene: dto::LolScene,
) -> Result<Vec<lol::Keys>, String> {
    GamesHandle::lol_preview(&model_id, &settings.sanitized(), scene)
}

/// Play a League of Legends scene on the keyboard for a moment (RAM only).
#[tauri::command]
fn games_try_lol(games: Games<'_>, scene: dto::LolScene) -> Result<(), String> {
    games.try_lol(scene)
}

/// A program's icon, `size`×`size` RGBA, read from its file (the program
/// isn't opened): lists of games and programs, a start card without a cover.
/// Only a program (`.exe`) on this computer: a shortcut's or a link's icon
/// could be fetched from elsewhere, and a network share can keep the call
/// waiting (`exe_icon` turns those away too).
#[tauri::command]
async fn program_icon(path: String, size: u32) -> Result<tauri::ipc::Response, String> {
    if !(16..=64).contains(&size) {
        return Err("icon size out of range".into());
    }
    if !kb_winsys::icon::is_local_program(&path) {
        return Err("not a program on this computer".into());
    }
    tauri::async_runtime::spawn_blocking(move || kb_winsys::icon::exe_icon(&path, size))
        .await
        .map_err(|e| e.to_string())?
        .map(tauri::ipc::Response::new)
        .ok_or_else(|| "no icon".to_string())
}

#[tauri::command]
fn keyboards(device: Device<'_>) -> Vec<KeyboardInfo> {
    device.snapshot.lock().map(|s| s.keyboards.clone()).unwrap_or_default()
}

/// Keyboards that look like SONiX or AJAZZ ones but aren't supported yet.
#[tauri::command]
fn unsupported_keyboards(device: Device<'_>) -> Vec<UnsupportedKeyboard> {
    device.snapshot.lock().map(|s| s.unsupported.clone()).unwrap_or_default()
}

/// A support request for the unsupported keyboard `id`: versions, the
/// keyboard's ids, names, collections and report descriptors (read from
/// Windows; nothing is sent to the keyboard).
#[tauri::command]
async fn unsupported_report(app: AppHandle, id: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let device = app.state::<Arc<DeviceHandle>>();
        let details = device.call(|reply| Request::DescribeUnsupported { id, reply })?;
        let windows = kb_winsys::os::windows_release()
            .map_or_else(|| format!("unknown (build {})", os_build()), |r| r.describe());
        Ok(diagnostics::support_request(
            &app.package_info().name,
            &channel::version_line(&app.package_info().version.to_string()),
            &windows,
            &details,
        ))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
fn refresh_keyboards(device: Device<'_>) -> Result<(), String> {
    device.send(Request::Refresh)
}

/// The user said to write on this untested firmware version ("1.07") for
/// the rest of the session (asked after a `firmware-unverified` refusal).
#[tauri::command]
fn confirm_firmware(device: Device<'_>, firmware: String) -> Result<(), String> {
    tracing::debug!(%firmware, "ipc: confirm_firmware");
    device.send(Request::ConfirmFirmware(firmware))
}

/// The untested firmware version the clock sync on connect waits on, if
/// any: the window may open after the question (`firmware-unverified`)
/// went out.
#[tauri::command]
fn firmware_question(device: Device<'_>) -> Option<String> {
    device.snapshot.lock().ok().and_then(|s| s.clock_waits_for.clone())
}

/// Settings files that could not be read at start-up and went back to
/// their defaults, not yet reported to the user.
#[tauri::command]
fn settings_resets() -> Vec<SettingsReset> {
    settings::unshown_resets().into_iter().map(SettingsReset::from).collect()
}

/// The UI showed the notice about the resets; do not report them again.
#[tauri::command]
fn dismiss_settings_resets() {
    settings::mark_resets_shown();
}

#[tauri::command]
fn lighting_catalog() -> Vec<EffectInfo> {
    EffectInfo::catalog()
}

/// Store a firmware effect (flash write). Runs off the main thread.
#[tauri::command]
async fn apply_effect(device: Device<'_>, request: EffectRequest) -> Result<(), String> {
    tracing::debug!(?request, "ipc: apply_effect");
    let settings = request.to_settings()?;
    let handle = device.inner().clone();
    tauri::async_runtime::spawn_blocking(move || handle.call(|reply| Request::ApplyEffect(settings, reply)))
        .await
        .map_err(|e| e.to_string())?
}

/// Store per-key colours (flash write). Runs off the main thread.
#[tauri::command]
async fn apply_per_key(device: Device<'_>, colors: Vec<LedColor>, brightness: u8) -> Result<(), String> {
    tracing::debug!(keys = colors.len(), brightness, "ipc: apply_per_key");
    let colors: Vec<(u8, [u8; 3])> = colors.into_iter().map(|c| (c.led, [c.r, c.g, c.b])).collect();
    let handle = device.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        handle.call(|reply| Request::ApplyPerKey { colors, brightness, reply })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Start/update (`Some`) or stop (`None`) the RAM-only live frame.
/// `brightness` (0–5, default 5) dims after calibration with the
/// firmware's own brightness scale, so a preview matches the saved design.
#[tauri::command]
fn set_live_frame(device: Device<'_>, colors: Option<Vec<LedColor>>, brightness: Option<u8>) -> Result<(), String> {
    tracing::trace!(keys = colors.as_ref().map(Vec::len), brightness, "ipc: set_live_frame");
    let level = kb_protocol::sonix::level_factor(brightness.unwrap_or(5));
    let frame = colors.map(|c| LiveFrame { colors: c.into_iter().map(|c| (c.led, [c.r, c.g, c.b])).collect(), level });
    device.send(Request::SetLive(frame))
}

/// Everything a key can be assigned.
#[tauri::command]
fn keymap_catalog() -> KeymapCatalog {
    KeymapCatalog::build()
}

/// What the app last wrote to the keymap of the keyboards with this record
/// id (`KeyboardInfo.recordId`). The keyboard cannot report its keymap;
/// layers never written are the factory default.
#[tauri::command]
fn keymap_state(device: Device<'_>, record_id: String) -> KeymapState {
    let snap = device.snapshot.lock();
    snap.ok().and_then(|s| s.keymaps.models.get(&record_id).map(KeymapState::from)).unwrap_or_default()
}

/// Write one keymap layer of the USB keyboard (flash write) and record it.
/// The whole layer is replaced: keys not listed go back to the default.
#[tauri::command]
async fn apply_keymap(
    device: Device<'_>,
    layer: KeymapLayer,
    assignments: Vec<KeyAssignment>,
    base: Option<String>,
) -> Result<KeymapState, String> {
    tracing::debug!(?layer, keys = assignments.len(), "ipc: apply_keymap");
    let entries = assignments.into_iter().map(|a| (a.led, a.action.into())).collect();
    let handle = device.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        handle.call(|reply| Request::ApplyKeymap { layer: layer.into(), entries, base, reply })
    })
    .await
    .map_err(|e| e.to_string())?
    .map(|k| KeymapState::from(&k))
}

/// Record the keyboard behind the 2.4 GHz receiver as using its factory key
/// layout (both layers all-default), with nothing sent to it: the user
/// confirmed it was never remapped (or was reset). The pending save can then
/// proceed.
#[tauri::command]
fn assume_factory_keymap(device: Device<'_>) -> Result<KeymapState, String> {
    tracing::debug!("ipc: assume_factory_keymap");
    device.call(|reply| Request::AssumeFactoryKeymap { reply }).map(|k| KeymapState::from(&k))
}

/// What the app last wrote to the macro memory of the keyboards with this
/// record id (`KeyboardInfo.recordId`), with the limits.
#[tauri::command]
fn macros_state(device: Device<'_>, record_id: String) -> MacrosState {
    let snap = device.snapshot.lock();
    let stored = snap.ok().and_then(|s| s.macros.models.get(&record_id).cloned()).unwrap_or_default();
    MacrosState::from(&stored)
}

/// Write every macro of the USB keyboard (flash write) and record them.
/// Slot `i` is macro `i`; `null` leaves a slot unused so later slots keep
/// their numbers.
#[tauri::command]
async fn apply_macros(
    device: Device<'_>,
    slots: Vec<Option<MacroInfo>>,
    base: Option<String>,
) -> Result<MacrosState, String> {
    tracing::debug!(slots = slots.len(), "ipc: apply_macros");
    let slots = slots.into_iter().map(|m| m.map(Into::into)).collect();
    let handle = device.inner().clone();
    tauri::async_runtime::spawn_blocking(move || handle.call(|reply| Request::ApplyMacros { slots, base, reply }))
        .await
        .map_err(|e| e.to_string())?
        .map(|m| MacrosState::from(&m))
}

/// The keyboard's own options as this app last sent them
/// (`keyboard-settings.json`), or AJAZZ's defaults marked unconfirmed. The
/// keyboard has no read-back, so this record is all the app knows.
#[tauri::command]
fn keyboard_settings_state(device: Device<'_>, record_id: String) -> KeyboardSettingsState {
    let snap = device.snapshot.lock();
    let stored = snap
        .ok()
        .and_then(|s| s.keyboard_settings.models.get(&record_id).copied())
        .unwrap_or_else(crate::settings::StoredKeyboardSettings::assumed_default);
    KeyboardSettingsState::from(&stored)
}

/// Store the keyboard's options over the 2.4 GHz receiver: one stored write
/// for all six values (flash). Refused on the cable, whose frame is not
/// verified yet. Nothing is sent when the record already matches, and the
/// record changes only after the keyboard's echo.
#[tauri::command]
async fn apply_keyboard_settings(
    device: Device<'_>,
    settings: KeyboardSettingsValues,
) -> Result<KeyboardSettingsState, String> {
    tracing::debug!(?settings, "ipc: apply_keyboard_settings");
    let handle = device.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        handle.call(|reply| Request::ApplyKeyboardSettings { settings, reply })
    })
    .await
    .map_err(|e| e.to_string())?
    .map(|s| KeyboardSettingsState::from(&s))
}

/// Keyboard clock sync state (`clock-changed` events report updates).
#[tauri::command]
fn clock_status(device: Device<'_>) -> ClockStatus {
    ClockStatus::from(device.snapshot.lock().map(|s| s.clock).unwrap_or_default())
}

/// Set the keyboard clock to the PC's local time now (USB only). The
/// keyboard's screen switches to its clock page.
#[tauri::command]
async fn sync_clock(device: Device<'_>) -> Result<ClockStatus, String> {
    tracing::debug!("ipc: sync_clock");
    let handle = device.inner().clone();
    tauri::async_runtime::spawn_blocking(move || handle.call(Request::SyncClock))
        .await
        .map_err(|e| e.to_string())?
        .map(ClockStatus::from)
}

/// Turn automatic clock sync (on USB connect, at most once a day) on or off.
#[tauri::command]
fn set_clock_auto(device: Device<'_>, enabled: bool) -> Result<ClockStatus, String> {
    tracing::debug!(enabled, "ipc: set_clock_auto");
    device.call(|reply| Request::SetClockAuto(enabled, reply)).map(ClockStatus::from)
}

/// Mirror the colours shown on the keyboard into the UI (`lighting-mirror`
/// events). `hint` says what the app last saved to the keyboard; it
/// resolves the read-back's ambiguous red channel.
#[tauri::command]
fn set_mirror(device: Device<'_>, enabled: bool, hint: Option<MirrorHint>) -> Result<(), String> {
    tracing::debug!(enabled, ?hint, "ipc: set_mirror");
    if !enabled {
        return device.send(Request::SetMirror(None));
    }
    let expect = match hint {
        None => MirrorExpect { level: kb_protocol::sonix::MAX_LEVEL, colors: Expected::Unknown },
        Some(h) => {
            let colors = if let Some(keys) = h.keys {
                Expected::PerKey(keys.into_iter().map(|c| (c.led, [c.r, c.g, c.b])).collect())
            } else if let Some(hex) = h.color {
                Expected::Uniform(dto::parse_hex(&hex)?)
            } else {
                Expected::Unknown
            };
            MirrorExpect { level: h.brightness, colors }
        }
    };
    device.send(Request::SetMirror(Some(expect)))
}

#[tauri::command]
fn calibration(device: Device<'_>) -> CalibrationInfo {
    let current = device.snapshot.lock().map(|s| s.calibration).unwrap_or_default();
    CalibrationInfo {
        current: current.into(),
        factory: LedCalibration::DEFAULT.into(),
        gamma_min: GAMMA_MIN,
        gamma_max: GAMMA_MAX,
    }
}

/// Use a new calibration at once; with `persist` also save it to disk.
/// The UI previews while a slider moves and persists when it settles.
#[tauri::command]
fn set_calibration(app: AppHandle, device: Device<'_>, calibration: Calibration, persist: bool) -> Result<(), String> {
    let cal = LedCalibration::from(calibration);
    if let Ok(mut s) = device.snapshot.lock() {
        s.calibration = cal;
    }
    device.send(Request::SetCalibration(cal))?;
    if persist {
        let dir = app.path().app_config_dir().map_err(|e| e.to_string())?;
        settings::save_calibration(&dir, cal).map_err(|e| format!("calibration not saved: {e}"))?;
        tracing::info!(?cal, "calibration saved");
    }
    Ok(())
}

/// The UI reports whether any page has changes not stored on the keyboard.
#[tauri::command]
fn set_unsaved(guard: State<'_, CloseGuard>, unsaved: bool) {
    guard.unsaved.store(unsaved, Ordering::SeqCst);
}

/// The UI is showing the unsaved-changes dialog for a close request.
#[tauri::command]
fn ack_close_request(guard: State<'_, CloseGuard>) {
    guard.acked.store(true, Ordering::SeqCst);
}

/// Close the window after the user chose to save or discard. `destroy`
/// skips the close-requested hook, so the dialog does not come back.
#[tauri::command]
fn close_window(window: WebviewWindow) -> Result<(), String> {
    // A quit, as the close request that asked first said already.
    Background::tell_agents(window.app_handle(), true);
    window.destroy().map_err(|e| e.to_string())
}

/// The user stayed after "Quit" in the tray asked about unsaved changes:
/// closing hides the window again.
#[tauri::command]
fn quit_cancelled(app: AppHandle, background: State<'_, Arc<Background>>) {
    background.quit_cancelled();
    Background::tell_agents(&app, false);
}

/// Whether the window is on screen (hidden: running in the tray; or
/// minimized).
#[tauri::command]
fn window_shown(window: WebviewWindow) -> bool {
    window.is_visible().unwrap_or(true) && !window.is_minimized().unwrap_or(false)
}

// Off the main thread: the Store build asks Windows for its startup task
// and waits for the answer.
#[tauri::command]
async fn background_state(background: State<'_, Arc<Background>>) -> Result<BackgroundSettings, String> {
    let background = background.inner().clone();
    tauri::async_runtime::spawn_blocking(move || background.settings()).await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn background_configure(
    background: State<'_, Arc<Background>>,
    settings: BackgroundSettings,
) -> Result<BackgroundSettings, String> {
    let background = background.inner().clone();
    tauri::async_runtime::spawn_blocking(move || background.configure(settings)).await.map_err(|e| e.to_string())?
}

/// Open Windows' startup settings or the Store's updates page (the Store
/// build; fixed addresses only).
#[tauri::command]
fn open_windows_page(page: WindowsPage) -> Result<(), String> {
    kb_winsys::shell::open_windows_page(match page {
        WindowsPage::StartupApps => kb_winsys::shell::WindowsPage::StartupApps,
        WindowsPage::StoreUpdates => kb_winsys::shell::WindowsPage::StoreUpdates,
        WindowsPage::InstalledApps => kb_winsys::shell::WindowsPage::InstalledApps,
    })
}

/// Updates: what the app knows about a newer version (updates.rs).
#[tauri::command]
fn update_state(updates: State<'_, Arc<updates::Updates>>) -> UpdateState {
    updates.state()
}

/// Look on GitHub now.
#[tauri::command]
async fn update_check(updates: State<'_, Arc<updates::Updates>>) -> Result<UpdateState, String> {
    Ok(updates.check().await)
}

/// What the app does about new versions by itself.
#[tauri::command]
fn update_mode(updates: State<'_, Arc<updates::Updates>>, mode: UpdateMode) -> UpdateState {
    updates.set_mode(mode)
}

/// Download the update found and install it: the app closes, the installer
/// runs and opens the new version.
#[tauri::command]
fn update_install(updates: State<'_, Arc<updates::Updates>>) -> Result<UpdateState, String> {
    updates.install()
}

/// Stop the download.
#[tauri::command]
fn update_cancel(updates: State<'_, Arc<updates::Updates>>) -> UpdateState {
    updates.cancel()
}

/// The tray menu's words in the UI language.
#[tauri::command]
fn tray_texts(app: AppHandle, background: State<'_, Arc<Background>>, texts: TrayTexts) {
    background.set_texts(texts);
    tray::refresh(&app);
}

/// Open one of the project's own pages (the support list) in the browser.
#[tauri::command]
fn open_link(url: String) -> Result<(), String> {
    notify::open_project_page(&url)
}

/// Open a new issue on the project's GitHub page with its form, the title
/// and (for a keyboard) the model filled in.
#[tauri::command]
fn open_issue(kind: IssueKind, title: String, model: Option<String>) -> Result<(), String> {
    notify::open_issue_form(kind, &title, model.as_deref())
}

/// The newest crash note from an earlier run not offered yet, if any.
#[tauri::command]
fn crash_pending(app: AppHandle) -> Option<CrashNote> {
    let dir = app.path().app_log_dir().ok()?;
    logging::unseen_crash(&dir).map(|(name, text)| CrashNote { name, text })
}

/// The crash note `name` was offered: don't offer it again.
#[tauri::command]
fn crash_seen(app: AppHandle, name: String) -> Result<(), String> {
    let dir = app.path().app_log_dir().map_err(|e| e.to_string())?;
    logging::mark_crash_seen(&dir, &name).map_err(|e| format!("crash note not marked: {e}"))
}

#[tauri::command]
fn ui_environment(env: State<'_, UiEnvironment>) -> UiEnvironment {
    env.inner().clone()
}

#[tauri::command]
fn set_window_theme(window: WebviewWindow, theme: ThemePreference) -> Result<(), String> {
    let t = match theme {
        ThemePreference::System => None,
        ThemePreference::Dark => Some(tauri::Theme::Dark),
        ThemePreference::Light => Some(tauri::Theme::Light),
    };
    window.set_theme(t).map_err(|e| e.to_string())
}

// ------------------------------------------------------ data and diagnostics

/// The Lighting page's saved state (`lighting.ts`); `null` when none was
/// saved here yet (the UI then moves its old local copy over).
#[tauri::command]
fn lighting_state(app: AppHandle) -> Option<serde_json::Value> {
    let dir = app.path().app_config_dir().ok()?;
    lighting::load(&dir).map(serde_json::Value::Object)
}

#[tauri::command]
fn lighting_save(app: AppHandle, state: serde_json::Value) -> Result<(), String> {
    let state = lighting::check(state)?;
    let dir = app.path().app_config_dir().map_err(|e| e.to_string())?;
    lighting::save(&dir, state).map_err(|e| format!("lighting not saved: {e}"))?;
    // Which profile the keyboard has may have changed.
    tray::refresh(&app);
    Ok(())
}

/// A UI failure (a page that crashed, an action that failed) for the log.
/// Situations the user can fix arrive as "action refused: …" and are logged
/// as warnings (lib/errors.ts `EXPECTED`).
#[tauri::command]
fn log_ui_error(message: String) {
    let message: String = message.chars().take(4_000).collect();
    if message.starts_with("action refused:") {
        tracing::warn!(target: "ui", "{message}");
    } else {
        tracing::error!(target: "ui", "{message}");
    }
}

/// The diagnostics report, plain text for the clipboard. A problem report
/// passes what happened (`context`: an error, a crash note) for the top.
#[tauri::command]
async fn diagnostics_report(app: AppHandle, language: String, context: Option<String>) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let (keyboards, aa): (Vec<String>, Vec<String>) = app
            .state::<Arc<DeviceHandle>>()
            .snapshot
            .lock()
            .map(|s| (s.keyboards.iter().map(diagnostics::keyboard_line).collect(), s.aa_diagnostics.clone()))
            .unwrap_or_default();
        let facts = diagnostics::Facts {
            app_name: app.package_info().name.clone(),
            app_version: channel::version_line(&app.package_info().version.to_string()),
            time: {
                let now = crate::zones::now();
                now.timestamp().display_with_offset(now.offset()).to_string()
            },
            windows: kb_winsys::os::windows_release()
                .map_or_else(|| format!("unknown (build {})", os_build()), |r| r.describe()),
            webview: tauri::webview_version().unwrap_or_else(|e| format!("unknown ({e})")),
            ui_language: language.chars().take(8).collect(),
            context,
            keyboards,
            aa,
            data_files: app.path().app_config_dir().map(|d| diagnostics::data_files(&d)).unwrap_or_default(),
            log_lines: app
                .path()
                .app_log_dir()
                .map(|d| logging::recent_lines(&d, diagnostics::LOG_LINES))
                .unwrap_or_default(),
        };
        diagnostics::report(&facts)
    })
    .await
    .map_err(|e| e.to_string())
}

/// Open the log or the data folder in Explorer.
#[tauri::command]
fn open_folder(app: AppHandle, folder: AppFolder) -> Result<(), String> {
    let dir = match folder {
        AppFolder::Logs => app.path().app_log_dir(),
        AppFolder::Data => app.path().app_config_dir(),
    }
    .map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("folder not opened: {e}"))?;
    diagnostics::reveal(&channel::shown_folder(&dir), false)
}

/// Write a backup file into the Downloads folder (`backup.rs` has the
/// format). Calendar addresses go in only with `with_addresses`.
#[tauri::command]
async fn backup_export(app: AppHandle, with_addresses: bool, file_name: String) -> Result<BackupExported, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let bytes = backup::collect(&app, with_addresses)?.encode()?;
        let downloads = app.path().download_dir().ok();
        let in_downloads = downloads.is_some();
        let dir = downloads
            .or_else(|| app.path().document_dir().ok())
            .or_else(|| app.path().home_dir().ok())
            .ok_or("no folder to save the backup in")?;
        let path = backup::write_new(&dir, &file_name, &bytes).map_err(|e| format!("backup not saved: {e}"))?;
        tracing::info!(bytes = bytes.len(), with_addresses, "backup exported");
        let file = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if let Ok(mut last) = app.state::<LastExport>().0.lock() {
            *last = Some(path);
        }
        Ok(BackupExported { file, in_downloads })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Show the last exported file in Explorer.
#[tauri::command]
fn backup_reveal(last: State<'_, LastExport>) -> Result<(), String> {
    let path = last.0.lock().map_err(|_| "export unavailable")?.clone().ok_or("nothing exported yet")?;
    diagnostics::reveal(&path, true)
}

/// Read and check a backup file (the body is its bytes) and keep it for
/// `backup_import`. Nothing changes yet.
#[tauri::command]
async fn backup_inspect(app: AppHandle, request: tauri::ipc::Request<'_>) -> Result<BackupSummary, String> {
    let tauri::ipc::InvokeBody::Raw(data) = request.body() else {
        return Err("expected binary data".into());
    };
    if data.len() > backup::MAX_BYTES {
        return Err(backup::ERR_TOO_LARGE.into());
    }
    let data = data.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let parsed = backup::parse(&data)?;
        drop(data);
        let library = app.state::<Arc<Mutex<ScreenLibrary>>>();
        let ids: std::collections::HashSet<String> =
            lock_library(&library)?.state("").items.into_iter().map(|i| i.id).collect();
        let (pending, summary) = backup::check(parsed, &|id| ids.contains(id))?;
        *app.state::<PendingImport>().0.lock().map_err(|_| "import unavailable")? = Some(pending);
        tracing::info!(sections = summary.sections.len(), "backup read");
        Ok(summary)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Restore the chosen parts of the backup `backup_inspect` read. Nothing is
/// written to the keyboard (see `backup.rs`).
#[tauri::command]
async fn backup_import(app: AppHandle, sections: Vec<BackupSection>) -> Result<BackupImported, String> {
    let pending = app
        .state::<PendingImport>()
        .0
        .lock()
        .map_err(|_| "import unavailable")?
        .take()
        .ok_or(backup::ERR_NOTHING_PENDING)?;
    let handle = app.clone();
    let imported = tauri::async_runtime::spawn_blocking(move || backup::apply(&handle, pending, &sections))
        .await
        .map_err(|e| e.to_string());
    tray::refresh(&app);
    imported
}

/// The user closed the import without restoring anything.
#[tauri::command]
fn backup_cancel(pending: State<'_, PendingImport>) {
    if let Ok(mut p) = pending.0.lock() {
        *p = None;
    }
}

// ----------------------------------------------------------------- profiles

pub(crate) fn lock_profiles(p: &Mutex<ProfileStore>) -> Result<std::sync::MutexGuard<'_, ProfileStore>, String> {
    p.lock().map_err(|_| "profiles unavailable".to_string())
}

fn now_ms() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_millis() as f64)
}

/// The record id of the keyboard of `model_id` the app shows (the cable
/// first, as `useActiveKeyboard`): its records are kept per command family.
/// While none is connected, the model's own family's: the model id for an
/// "04 xx" model (the AK980 PRO, as before families), `<model>.aa` for a
/// model that speaks only "AA" (the AK980 V2 PRO).
fn record_of(keyboards: &[KeyboardInfo], model_id: &str) -> String {
    let own = || {
        kb_devices::catalogue()
            .ok()
            .and_then(|models| models.iter().find(|m| m.id == model_id))
            .map_or_else(|| model_id.to_string(), |m| driver::family::record_id(model_id, m.protocol))
    };
    keyboards
        .iter()
        .filter(|k| k.model_id == model_id)
        .min_by_key(|k| k.focus_rank())
        .map_or_else(own, |k| k.record_id.clone())
}

/// What the keyboard of `model_id` has, as this computer recorded it: the
/// keymap and macro records, the Lighting page's record, the library item
/// on the GIF page (profiles.rs), under the keyboard's record id
/// ([`record_of`]). Editors' unsaved drafts are not in it. A profile still
/// fits by model id, so it goes to either family's keyboards.
pub(crate) fn profile_current(app: &AppHandle, model_id: &str) -> Result<profiles::Current, String> {
    let (keymap, macros, kept, record) = {
        let device = app.state::<Arc<DeviceHandle>>();
        let snap = device.snapshot.lock().map_err(|_| "device state unavailable")?;
        let record = record_of(&snap.keyboards, model_id);
        let stored = snap.keymaps.models.get(&record);
        let both = |l: &settings::StoredLayer| l.fixed.iter().chain(&l.builtin).copied().collect::<Vec<u8>>();
        let kept = profiles::KeptOnKeyboard {
            base: stored.map(|k| both(&k.base)).unwrap_or_default(),
            fn_layer: stored.map(|k| both(&k.fn_layer)).unwrap_or_default(),
            macros: snap
                .macros
                .models
                .get(&record)
                .map(|m| m.fixed.iter().map(|f| f.slot).collect())
                .unwrap_or_default(),
            base_pinned: stored.map(|k| k.base.pinned.clone()).unwrap_or_default(),
            fn_pinned: stored.map(|k| k.fn_layer.pinned.clone()).unwrap_or_default(),
        };
        (
            profiles::ProfileKeymap::from_record(stored),
            snap.macros.models.get(&record).map(|m| m.slots.clone()).unwrap_or_default(),
            kept,
            record,
        )
    };
    let lighting = app
        .path()
        .app_config_dir()
        .ok()
        .and_then(|dir| lighting::load(&dir))
        .and_then(|state| profiles::ProfileLighting::from_record(&state));
    let screen = {
        let library = app.state::<Arc<Mutex<ScreenLibrary>>>();
        let state = lock_library(&library)?.state(&record);
        let shown = state.shown.as_deref();
        state
            .items
            .iter()
            .find(|i| Some(i.id.as_str()) == shown)
            .map(|i| profiles::ProfileScreen { id: i.id.clone(), name: i.name.clone() })
    };
    Ok(profiles::Current {
        model_id: model_id.to_string(),
        lighting,
        keymap,
        macros: profiles::trimmed(macros),
        screen,
        kept,
    })
}

fn profiles_of(app: &AppHandle, model_id: &str) -> Result<ProfilesState, String> {
    let current = profile_current(app, model_id)?;
    let items: std::collections::HashMap<String, (String, u32)> = {
        let library = app.state::<Arc<Mutex<ScreenLibrary>>>();
        let state = lock_library(&library)?.state("");
        state.items.into_iter().map(|i| (i.id, (i.name, i.pages))).collect()
    };
    let lookup =
        |id: &str| items.get(id).map(|(name, pages)| profiles::LibraryItem { name: name.clone(), pages: *pages });
    let store = app.state::<Arc<Mutex<ProfileStore>>>();
    let state = lock_profiles(&store)?.state(&current, &lookup);
    Ok(state)
}

/// The profiles for the tray menu, for the keyboard the UI shows (USB
/// first, as `useActiveKeyboard`); `true` when one is connected.
fn tray_profiles(app: &AppHandle) -> Option<(ProfilesState, bool)> {
    let model_id = {
        let device = app.try_state::<Arc<DeviceHandle>>()?;
        let snap = device.snapshot.lock().ok()?;
        let rank = |k: &&KeyboardInfo| match k.connection {
            dto::Connection::Usb => 0,
            dto::Connection::Dongle => 1,
            dto::Connection::Bluetooth => 2,
        };
        snap.keyboards.iter().min_by_key(rank).map(|k| k.model_id.clone())
    };
    let connected = model_id.is_some();
    profiles_of(app, model_id.as_deref().unwrap_or_default()).ok().map(|s| (s, connected))
}

/// The profiles for the keyboard of `model_id`: which one it has, what
/// loading each would write.
#[tauri::command]
fn profiles_state(app: AppHandle, model_id: String) -> Result<ProfilesState, String> {
    profiles_of(&app, &model_id)
}

/// A new profile from what the keyboard has (the chosen parts).
#[tauri::command]
fn profiles_create(
    app: AppHandle,
    profiles: Profiles<'_>,
    model_id: String,
    name: String,
    parts: ProfileParts,
) -> Result<ProfileSaved, String> {
    tracing::debug!(?parts, "ipc: profiles_create");
    let current = profile_current(&app, &model_id)?;
    let p = lock_profiles(&profiles)?.create(&name, parts, &current, now_ms())?;
    tracing::info!(parts = ?p.parts(), "profile created");
    tray::refresh(&app);
    Ok(ProfileSaved { id: p.id, name: p.name })
}

/// The profile's parts from what the keyboard has now.
#[tauri::command]
fn profiles_update(app: AppHandle, profiles: Profiles<'_>, model_id: String, id: String) -> Result<(), String> {
    tracing::debug!(%id, "ipc: profiles_update");
    let current = profile_current(&app, &model_id)?;
    lock_profiles(&profiles)?.update(&id, &current, now_ms())?;
    tray::refresh(&app);
    Ok(())
}

#[tauri::command]
fn profiles_rename(app: AppHandle, profiles: Profiles<'_>, id: String, name: String) -> Result<(), String> {
    tracing::debug!(%id, "ipc: profiles_rename");
    lock_profiles(&profiles)?.rename(&id, &name, now_ms())?;
    tray::refresh(&app);
    Ok(())
}

/// A copy named `name` (made unique when taken).
#[tauri::command]
fn profiles_duplicate(
    app: AppHandle,
    profiles: Profiles<'_>,
    id: String,
    name: String,
) -> Result<ProfileSaved, String> {
    tracing::debug!(%id, "ipc: profiles_duplicate");
    let p = lock_profiles(&profiles)?.duplicate(&id, &name, now_ms())?;
    tray::refresh(&app);
    Ok(ProfileSaved { id: p.id, name: p.name })
}

#[tauri::command]
fn profiles_delete(app: AppHandle, profiles: Profiles<'_>, id: String) -> Result<(), String> {
    tracing::debug!(%id, "ipc: profiles_delete");
    lock_profiles(&profiles)?.delete(&id)?;
    tray::refresh(&app);
    Ok(())
}

/// Write one profile to a file in the Downloads folder, its screen picture
/// with it (profiles.rs has the format).
#[tauri::command]
async fn profiles_export(
    app: AppHandle,
    profiles: Profiles<'_>,
    id: String,
    file_name: String,
) -> Result<BackupExported, String> {
    if id == profiles::DEFAULT_ID {
        return Err(profiles::ERR_BUILT_IN.into());
    }
    let profile = lock_profiles(&profiles)?.get(&id).ok_or(profiles::ERR_UNKNOWN)?;
    tauri::async_runtime::spawn_blocking(move || {
        let picture = profile.screen.as_ref().and_then(|s| {
            let library = app.state::<Arc<Mutex<ScreenLibrary>>>();
            let lib = library.lock().ok()?;
            let item = lib.state("").items.into_iter().find(|i| i.id == s.id)?;
            let data = lib.data(&s.id).map_err(|e| tracing::warn!("profile picture left out: {e}")).ok()?;
            Some((item, data))
        });
        let screen = picture.as_ref().map(|(i, data)| (i.name.as_str(), i.kind, i.created_ms, data.as_slice()));
        let bytes = profiles::export(&profile, screen, &app.package_info().version.to_string(), now_ms())?;
        let downloads = app.path().download_dir().ok();
        let in_downloads = downloads.is_some();
        let dir = downloads
            .or_else(|| app.path().document_dir().ok())
            .or_else(|| app.path().home_dir().ok())
            .ok_or("no folder to save the profile in")?;
        let path = backup::write_new(&dir, &file_name, &bytes).map_err(|e| format!("profile not saved: {e}"))?;
        tracing::info!(bytes = bytes.len(), "profile exported");
        let file = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if let Ok(mut last) = app.state::<LastExport>().0.lock() {
            *last = Some(path);
        }
        Ok(BackupExported { file, in_downloads })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Add the profile in a file (the body is its bytes). It is checked whole
/// first; its screen picture goes into the library.
#[tauri::command]
async fn profiles_import(app: AppHandle, request: tauri::ipc::Request<'_>) -> Result<ProfileSaved, String> {
    let tauri::ipc::InvokeBody::Raw(data) = request.body() else {
        return Err("expected binary data".into());
    };
    if data.len() > profiles::MAX_FILE_BYTES {
        return Err(profiles::ERR_TOO_LARGE.into());
    }
    let data = data.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let imported = profiles::check_import(profiles::parse(&data)?)?;
        drop(data);
        let mut profile = imported.profile;
        if let Some((name, kind, anim)) = imported.picture {
            let library = app.state::<Arc<Mutex<ScreenLibrary>>>();
            let item =
                lock_library(&library)?.add(&name, kind, &anim).map_err(|e| format!("picture not saved: {e}"))?;
            profile.screen = Some(profiles::ProfileScreen { id: item.id, name: item.name });
        }
        let store = app.state::<Arc<Mutex<ProfileStore>>>();
        let p = lock_profiles(&store)?.add(profile, now_ms())?;
        tracing::info!(parts = ?p.parts(), "profile imported");
        tray::refresh(&app);
        Ok(ProfileSaved { id: p.id, name: p.name })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Writes of a profile load, through the device actor's requests: every
/// check before a write applies (several keyboards, other programs,
/// untested firmware) and each is announced as a flash write.
pub(crate) struct DeviceWriter<'a> {
    pub(crate) device: &'a DeviceHandle,
    pub(crate) config_dir: Option<PathBuf>,
}

impl profiles::Writer for DeviceWriter<'_> {
    fn effect(&mut self, effect: kb_protocol::sonix::EffectSettings) -> Result<(), String> {
        self.device.call(|reply| Request::ApplyEffect(effect, reply))
    }

    fn per_key(&mut self, colors: Vec<(u8, [u8; 3])>, brightness: u8) -> Result<(), String> {
        self.device.call(|reply| Request::ApplyPerKey { colors, brightness, reply })
    }

    fn keymap(
        &mut self,
        layer: kb_protocol::sonix::keymap::Layer,
        entries: Vec<(u8, kb_protocol::sonix::keymap::KeyAction)>,
    ) -> Result<(), String> {
        self.device.call(|reply| Request::ApplyKeymap { layer, entries, base: None, reply }).map(|_| ())
    }

    fn macros(&mut self, slots: Vec<Option<settings::StoredMacro>>) -> Result<(), String> {
        self.device.call(|reply| Request::ApplyMacros { slots, base: None, reply }).map(|_| ())
    }

    fn lighting_stored(&mut self, l: &profiles::ProfileLighting) -> Result<(), String> {
        let dir = self.config_dir.as_deref().ok_or("no config directory")?;
        let state = lighting::after_store(lighting::load(dir), l.stored());
        lighting::save(dir, state).map_err(|e| format!("lighting not saved: {e}"))
    }
}

/// Put one part of a profile on the USB keyboard (flash writes), unless it
/// has it already. The UI runs the parts in order and stops at a failure;
/// the screen part is a library upload (`screen_upload`).
#[tauri::command]
async fn profiles_load(
    app: AppHandle,
    device: Device<'_>,
    profiles: Profiles<'_>,
    model_id: String,
    id: String,
    part: ProfilePart,
) -> Result<PartLoaded, String> {
    tracing::debug!(%id, ?part, "ipc: profiles_load");
    let profile = lock_profiles(&profiles)?.get(&id).ok_or(profiles::ERR_UNKNOWN)?;
    let handle = device.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let current = profile_current(&app, &model_id)?;
        let mut writer = DeviceWriter { device: &handle, config_dir: app.path().app_config_dir().ok() };
        let result = profiles::load_part(&profile, part, &current, &mut writer);
        match &result {
            Ok(r) => tracing::info!(?part, ?r, "profile part loaded"),
            Err(e) => tracing::warn!(?part, "profile part not loaded: {e}"),
        }
        result
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(windows)]
fn os_build() -> u32 {
    windows_version::OsVersion::current().build
}

#[cfg(not(windows))]
fn os_build() -> u32 {
    0
}

/// Shrink the (still hidden) main window when its configured size does not
/// fit the screen's work area, as on 1920×1080 at 125 % or 150 % scale,
/// then center it again. The configured size stays the upper bound and the
/// minimum size still applies.
fn fit_to_screen(window: &WebviewWindow) {
    let Ok(Some(monitor)) = window.current_monitor() else { return };
    let (Ok(outer), Ok(inner)) = (window.outer_size(), window.inner_size()) else { return };
    let area = monitor.work_area().size;
    // The frame (title bar, borders) sits around the inner size.
    let frame_w = outer.width.saturating_sub(inner.width);
    let frame_h = outer.height.saturating_sub(inner.height);
    let margin = (monitor.scale_factor() * 16.0) as u32;
    let max_w = area.width.saturating_sub(frame_w + 2 * margin);
    let max_h = area.height.saturating_sub(frame_h + 2 * margin);
    if inner.width <= max_w && inner.height <= max_h {
        return;
    }
    let size = tauri::PhysicalSize::new(inner.width.min(max_w), inner.height.min(max_h));
    tracing::info!(width = size.width, height = size.height, "window shrunk to fit the screen");
    let _ = window.set_size(size);
    let _ = window.center();
}

/// Apply the Windows 11 Mica backdrop when the OS supports it.
fn apply_backdrop(window: &WebviewWindow, build: u32) -> bool {
    if !cfg!(windows) || build < 22000 {
        return false;
    }
    use tauri::window::{Effect, EffectsBuilder};
    match window.set_effects(EffectsBuilder::new().effect(Effect::Mica).build()) {
        Ok(()) => true,
        Err(e) => {
            tracing::warn!("Mica unavailable: {e}");
            false
        }
    }
}

/// Keeps the library's "incomplete" mark in step with the device actor's
/// screen uploads, and refuses an upload that would cost the keyboard its
/// clock page before the user said yes (plan K-13): every upload passes
/// here, a library item (`screen_upload`), a live card and the live screen
/// going back to the own picture alike. The item to offer again: the one
/// uploaded, or for a live card the user's own picture.
fn screen_journal(library: &Arc<Mutex<ScreenLibrary>>) -> device::ScreenWriteHook {
    let library = library.clone();
    Box::new(move |step: ScreenWriteStep<'_>| {
        let Ok(mut lib) = library.lock() else { return Err("screen library unavailable".into()) };
        match step {
            ScreenWriteStep::Starting { label, record_id } => {
                if record_id.is_some_and(|r| lib.clock_page_at_risk(r)) {
                    return Err(ERR_CLOCK_PAGE.into());
                }
                let retry =
                    if label.starts_with("live:") { lib.live_own().map(|o| o.id) } else { Some(label.to_string()) };
                lib.write_starting(record_id, retry);
            }
            ScreenWriteStep::Ended { flash_written, ok } => lib.write_ended(flash_written, ok),
        }
        Ok(())
    })
}

/// The GitHub copy handed its start with Windows over (handoff.rs). Off the
/// UI thread: turning the startup task on waits for Windows.
/// A `keymotion:` address from a notification's button or its click
/// (updates.rs), or keymotion-cli's `keymotion://background`. Every address
/// but a valid "Update now" and that one opens the window.
fn open_app_link(app: &AppHandle, link: updates::Link) {
    if link == updates::Link::Background {
        // keymotion-cli asked for the app, which already runs (perhaps
        // still starting).
        tracing::debug!("asked to run in the background: already running");
        return;
    }
    let Some(updates) = app.try_state::<Arc<updates::Updates>>() else {
        tray::show_main(app);
        return;
    };
    match link {
        updates::Link::Open => tray::show_main(app),
        updates::Link::Update => updates.open_dialog(),
        updates::Link::Install { token } => updates.install_from_notice(&token),
        updates::Link::Background => {}
    }
}

fn take_startup(app: &AppHandle) {
    let Some(background) = app.try_state::<Arc<Background>>().map(|b| b.inner().clone()) else {
        tracing::warn!("start with Windows not taken over: the app is not ready");
        return;
    };
    std::thread::spawn(move || background.take_startup());
}

/// The app runs with the simulated keyboard (`KEYMOTION_SIM`).
static SIMULATED: AtomicBool = AtomicBool::new(false);

/// The app runs with the simulated keyboard (sim.rs): nothing of an
/// installed copy may be reached (the agents' pipe gets its own name).
pub(crate) fn simulated() -> bool {
    SIMULATED.load(Ordering::Relaxed)
}

type PortsMaker = Box<dyn FnOnce() -> driver::Ports + Send>;

/// Where the device actor finds keyboards: the HID subsystem, or in a
/// debug build with the simulator the keyboard `KEYMOTION_SIM` names
/// (then `true`). `Err`: the variable asks for a simulator this build does
/// not have, and the app does not start, so no real keyboard is reached by
/// mistake.
fn keyboard_source() -> Result<(PortsMaker, bool), String> {
    #[cfg(feature = "sim")]
    if let Some(board) = sim::SimBoard::from_env() {
        let board = board?;
        return Ok((Box::new(move || driver::Ports::Sim(board)), true));
    }
    #[cfg(not(feature = "sim"))]
    if cfg!(debug_assertions) && std::env::var("KEYMOTION_SIM").is_ok_and(|v| !v.trim().is_empty()) {
        return Err("KEYMOTION_SIM is set, but this build has no keyboard simulator (build with `--features sim`); \
                    not starting, so no real keyboard is reached"
            .into());
    }
    Ok((Box::new(driver::Ports::hid), false))
}

pub fn run() {
    logging::init();
    let (ports, simulated) = match keyboard_source() {
        Ok(source) => source,
        Err(e) => {
            tracing::error!("{e}");
            eprintln!("{e}");
            return;
        }
    };
    SIMULATED.store(simulated, Ordering::Relaxed);
    #[cfg_attr(not(feature = "sim"), allow(unused_mut))]
    let mut context = tauri::generate_context!();
    if simulated {
        // Its own data and log folders and single-instance lock, beside an
        // installed copy.
        #[cfg(feature = "sim")]
        {
            context.config_mut().identifier = sim::IDENTIFIER.to_string();
        }
        tracing::warn!(identifier = %context.config().identifier, "keyboard simulator: no real keyboard is reached");
    }
    // The GitHub copy steps aside for an installed Store copy; a second
    // start with Windows ends here. Not with the simulator.
    if !simulated && handoff::before_start() {
        return;
    }

    tauri::Builder::default()
        // One app at a time: two would send commands to the keyboard at
        // once. A second launch brings the open window forward instead,
        // unless Windows started it (it stays in the tray) or keymotion-cli
        // did (nothing changes).
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            // A notification's button or click: Windows started a second
            // copy with the app's own address.
            if let Some(link) = updates::link(&args) {
                open_app_link(app, link);
                return;
            }
            if args.iter().any(|a| a == handoff::ARG_TAKE_STARTUP) {
                take_startup(app);
            }
            if !args.iter().any(|a| a == tray::ARG_HIDDEN) && !tray::background_start(&args) {
                tray::show_main(app);
            }
        }))
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(CloseGuard::default())
        .manage(Arc::new(DriverGif::default()))
        .manage(PendingImport::default())
        .manage(LastExport::default())
        .on_page_load(|webview, payload| {
            if payload.event() == tauri::webview::PageLoadEvent::Started {
                agents_drawer_gone(webview.app_handle());
            }
        })
        .on_window_event(|window, event| {
            match event {
                tauri::WindowEvent::Destroyed => {
                    agents_drawer_gone(window.app_handle());
                    return;
                }
                tauri::WindowEvent::Resized(_) | tauri::WindowEvent::Focused(_) => {
                    tray::follow_minimized(window);
                    return;
                }
                _ => {}
            }
            let tauri::WindowEvent::CloseRequested { api, .. } = event else { return };
            // Kept in the tray: hiding loses nothing, so nothing to ask.
            if tray::hide_on_close(window) {
                api.prevent_close();
                return;
            }
            // Not kept in the tray: closing quits Keymotion, and the agents'
            // hooks leave it closed. Staying at the unsaved-changes question
            // undoes it (`quit_cancelled`).
            Background::tell_agents(window.app_handle(), true);
            let guard = window.state::<CloseGuard>();
            // A flash write (a live card, going back to the own picture)
            // asks too, even if the UI has not heard of it yet.
            let writing = flash_busy(window.app_handle());
            if !guard.unsaved.load(Ordering::SeqCst) && !writing {
                return;
            }
            api.prevent_close();
            guard.acked.store(false, Ordering::SeqCst);
            if let Err(e) = window.emit(EVENT_CLOSE_REQUESTED, ()) {
                tracing::warn!("close request not delivered: {e}");
            }
            let window = window.clone();
            std::thread::spawn(move || {
                std::thread::sleep(CLOSE_ACK_TIMEOUT);
                if !window.state::<CloseGuard>().acked.load(Ordering::SeqCst) {
                    // Never cut a write short: wait for it, then close.
                    let since = Instant::now();
                    while flash_busy(window.app_handle()) && since.elapsed() < device::SCREEN_UPLOAD_TIMEOUT {
                        std::thread::sleep(Duration::from_millis(250));
                    }
                    tracing::warn!("UI did not answer the close request; closing anyway");
                    let _ = window.destroy();
                }
            });
        })
        .setup(move |app| {
            let version = app.package_info().version.to_string();
            match app.path().app_log_dir() {
                Ok(dir) => logging::set_dir(&dir, &version),
                Err(e) => tracing::warn!("no log folder: {e}"),
            }
            // Notifications carry the app's name and logo (before anything
            // can show one).
            match app.path().app_local_data_dir() {
                Ok(dir) => notify::register(&app.config().identifier, &dir),
                Err(e) => tracing::warn!("no local data folder: {e}"),
            }
            let window = app.get_webview_window("main").expect("main window is declared in tauri.conf.json");
            fit_to_screen(&window);
            let build = os_build();
            tracing::info!(%version, os_build = build, "app started");
            let mica = apply_backdrop(&window, build);
            app.manage(UiEnvironment { app_version: app.package_info().version.to_string(), mica, os_build: build });
            let config_dir = app.path().app_config_dir().map_err(|e| tracing::warn!("no config directory: {e}")).ok();
            let calibration = config_dir.as_deref().map(settings::load_calibration).unwrap_or_default();
            let library = Arc::new(Mutex::new(ScreenLibrary::open(config_dir.as_deref())));
            app.manage(Arc::new(Mutex::new(ProfileStore::open(config_dir.as_deref()))));
            app.manage(Background::open(config_dir.clone()));
            let device = Arc::new(device::spawn(
                app.handle().clone(),
                calibration,
                config_dir.clone(),
                screen_journal(&library),
                ports,
            ));
            if simulated {
                let _ = window.set_title("Keymotion (keyboard simulator)");
            }
            let live = LiveHandle::spawn(app.handle().clone(), library.clone(), device.clone());
            app.manage(now_playing::spawn(app.handle().clone(), live.clone()));
            app.manage(PomodoroHandle::spawn(app.handle().clone(), live.clone(), device.clone(), config_dir.clone()));
            app.manage(GaugesHandle::spawn(app.handle().clone(), device.clone(), config_dir.clone()));
            app.manage(CalendarHandle::spawn(app.handle().clone(), live.clone(), device.clone(), config_dir.clone()));
            let updates = updates::Updates::spawn(app.handle().clone(), config_dir.clone());
            let after_update = updates.start_hidden();
            app.manage(updates);
            app.manage(RemindersHandle::spawn(app.handle().clone(), live.clone(), device.clone(), config_dir.clone()));
            let front = front::FrontHub::new();
            let games = GamesHandle::spawn(
                app.handle().clone(),
                live.clone(),
                device.clone(),
                front.clone(),
                config_dir.clone(),
            );
            app.manage(MusicHandle::spawn(app.handle().clone(), device.clone(), games.clone(), config_dir.clone()));
            app.manage(games);
            app.manage(AgentHandle::spawn(app.handle().clone(), device.clone(), config_dir.clone()));
            let host: Arc<dyn autoprofile::Host> = Arc::new(AutoHost { app: app.handle().clone() });
            app.manage(autoprofile::AutoProfiles::spawn(
                app.handle().clone(),
                device.clone(),
                front.clone(),
                host,
                config_dir,
            ));
            app.manage(front);
            app.manage(library);
            app.manage(device);
            app.manage(live);
            tray::start(app.handle())?;
            if std::env::args().any(|a| a == handoff::ARG_TAKE_STARTUP) {
                take_startup(app.handle());
            }
            // Started with Windows: only the tray icon shows. The GitHub
            // build's `Run` value passes `--hidden`; the Store build's
            // startup task passes nothing, Windows tells how it started.
            let at_sign_in = std::env::args().any(|a| a == tray::ARG_HIDDEN)
                || (channel::store() && kb_winsys::package::started_at_sign_in());
            // keymotion-cli started it for an agent: the tray icon only, and
            // not a start with Windows.
            let args: Vec<String> = std::env::args().collect();
            if tray::background_start(&args) {
                tracing::info!("started in the background for an agent, in the tray");
            // Just updated: the window as the last version left it.
            } else if after_update.unwrap_or(at_sign_in) {
                tracing::info!(after_update = after_update.is_some(), "started hidden, in the tray");
            } else {
                window.show()?;
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            keyboards,
            refresh_keyboards,
            confirm_firmware,
            firmware_question,
            settings_resets,
            dismiss_settings_resets,
            lighting_catalog,
            apply_effect,
            apply_per_key,
            set_live_frame,
            set_mirror,
            calibration,
            set_calibration,
            set_unsaved,
            ack_close_request,
            close_window,
            quit_cancelled,
            window_shown,
            background_state,
            background_configure,
            tray_texts,
            update_state,
            update_check,
            update_mode,
            update_install,
            update_cancel,
            open_windows_page,
            ui_environment,
            open_link,
            open_issue,
            crash_pending,
            crash_seen,
            unsupported_keyboards,
            unsupported_report,
            set_window_theme,
            clock_status,
            sync_clock,
            set_clock_auto,
            keymap_catalog,
            keymap_state,
            apply_keymap,
            assume_factory_keymap,
            macros_state,
            apply_macros,
            keyboard_settings_state,
            apply_keyboard_settings,
            screen_state,
            screen_add,
            screen_data,
            screen_rename,
            screen_remove,
            screen_upload,
            screen_upload_cancel,
            screen_ack_clock_page,
            keyboard_backups,
            keyboard_backup_restore,
            screen_find_driver_backup,
            screen_backup_from_driver,
            flash_write_state,
            set_write_reason,
            live_state,
            live_ack_factory,
            live_configure,
            live_submit,
            live_send_now,
            live_drop_waiting,
            now_playing_cover,
            agents_state,
            agents_save,
            agents_try,
            agents_clear_all,
            agents_undo,
            agents_connections,
            agents_connect_plan,
            agents_connect,
            agents_disconnect_plan,
            agents_disconnect,
            agents_card_drawn,
            agents_card_failed,
            agents_card_drawer_ready,
            pomodoro_state,
            pomodoro_control,
            pomodoro_configure,
            gauges_state,
            gauges_configure,
            gauges_watch,
            music_state,
            music_configure,
            music_watch,
            games_state,
            games_configure,
            games_mark,
            games_clear_history,
            games_try_lights,
            games_rescan,
            games_cover,
            program_icon,
            games_lol_preview,
            games_try_lol,
            autoprofile_state,
            autoprofile_configure,
            calendar_state,
            calendar_configure,
            calendar_add,
            calendar_update,
            calendar_remove,
            calendar_refresh,
            calendar_try_reminder,
            calendar_try_card,
            reminders_state,
            reminders_configure,
            reminders_save,
            reminders_remove,
            reminders_try,
            reminders_try_card,
            lighting_state,
            lighting_save,
            log_ui_error,
            diagnostics_report,
            open_folder,
            backup_export,
            backup_reveal,
            backup_inspect,
            backup_import,
            backup_cancel,
            profiles_state,
            profiles_create,
            profiles_update,
            profiles_rename,
            profiles_duplicate,
            profiles_delete,
            profiles_export,
            profiles_import,
            profiles_load
        ])
        .build(context)
        .expect("error while building Keymotion")
        .run(|_, _| {});
}

#[cfg(test)]
mod tests {
    use super::{percent_decode, record_of};
    use crate::dto::KeyboardInfo;
    use kb_core::detect::BlePeer;
    use kb_transport::hid::{Bus, HidInterface};

    #[test]
    fn records_go_with_the_keyboard_the_app_shows() {
        let collection = |pid, usage_page, bus, product: Option<&str>| HidInterface {
            vid: 0x0C45,
            pid,
            release: 0x0106,
            usage_page,
            usage: 1,
            interface_number: -1,
            bus,
            manufacturer: None,
            product: product.map(str::to_string),
            serial: None,
            path: format!("p-{pid:x}-{usage_page:x}"),
        };
        let peer = BlePeer { name: "AK980 PRO-1".into(), address: 1, address_text: "1".into(), connected: true };
        let cable = collection(0x8009, 0xFF13, Bus::Usb, Some("AK980 PRO"));
        let bluetooth = collection(0xFEFE, 0x0001, Bus::Bluetooth, None);
        let keyboards: Vec<KeyboardInfo> = kb_core::detect(&[cable, bluetooth], &[peer])
            .iter()
            .map(|k| KeyboardInfo::from_detected(k, None, None))
            .collect();
        assert_eq!(keyboards.len(), 2);
        // A "04 xx" keyboard's records are its model's, as before families.
        assert_eq!(record_of(&keyboards, "ajazz-ak980-pro"), "ajazz-ak980-pro");
        // Nothing connected: the model's own family's, the model id for
        // the AK980 PRO; the V2 PRO speaks only "AA".
        assert_eq!(record_of(&[], "ajazz-ak980-pro"), "ajazz-ak980-pro");
        assert_eq!(record_of(&keyboards, "ajazz-ak980-v2-pro"), "ajazz-ak980-v2-pro.aa");
        assert_eq!(record_of(&[], "ajazz-ak980-v2-pro"), "ajazz-ak980-v2-pro.aa");
        assert_eq!(record_of(&[], "no-such-model"), "no-such-model");
        // The cable comes first.
        let mut aa = keyboards.clone();
        let usb = aa.iter_mut().find(|k| k.connection == crate::dto::Connection::Usb).unwrap();
        usb.record_id = "ajazz-ak980-pro.aa".into();
        assert_eq!(record_of(&aa, "ajazz-ak980-pro"), "ajazz-ak980-pro.aa");
    }

    #[test]
    fn decodes_names_from_the_ui() {
        // encodeURIComponent("Kedi ğüşıöç 1/2") in the UI.
        assert_eq!(percent_decode("Kedi%20%C4%9F%C3%BC%C5%9F%C4%B1%C3%B6%C3%A7%201%2F2"), "Kedi ğüşıöç 1/2");
        assert_eq!(percent_decode("plain"), "plain");
        assert_eq!(percent_decode("bad%zz%4"), "bad%zz%4", "broken escapes stay as they are");
    }
}

// Typed bridge to the Rust backend. Types come from ts-rs bindings.
//
// Browser mock (development only): outside Tauri, `pnpm dev` in a browser
// uses stand-ins for the backend so the UI can be designed and tested
// (`?mock=usb|bluetooth|dongle|none`, `?fw=`, `?clock=wait`, `?reset=`, `?failPart=`,
// `?unsupported`, `?unsupported=receiver`, `?mock=newfw|old-8009`, `?mock=aa769&aa=…` (the AK980 PRO on 3.01),
// `?mock=aa8802&aa=…` (the AK980 V2 PRO on 1.29), `?crash`, `mock-close-requested`; lib/screen.ts, live.ts,
// pomodoro.ts, calendar.ts, reminders.ts and gauges.ts have their own). Every mock branch is guarded
// by `import.meta.env.DEV`, written out at the guard itself: Vite replaces
// it with `false` in a production build, so the mock code and its switches
// are not in the installed app. There, outside Tauri, calls reject (below).

import { invoke as tauriInvoke, isTauri, type InvokeArgs, type InvokeOptions } from "@tauri-apps/api/core";
import { listen as tauriListen, type EventCallback, type EventName, type UnlistenFn } from "@tauri-apps/api/event";
import type { KeyboardInfo } from "../bindings/KeyboardInfo";
import type { ThemePreference } from "../bindings/ThemePreference";
import type { UiEnvironment } from "../bindings/UiEnvironment";
import type { GeometryInfo } from "../bindings/GeometryInfo";
import type { EffectInfo } from "../bindings/EffectInfo";
import type { EffectRequest } from "../bindings/EffectRequest";
import type { LedColor } from "../bindings/LedColor";
import type { MirrorHint } from "../bindings/MirrorHint";
import type { ClockStatus } from "../bindings/ClockStatus";
import type { Calibration } from "../bindings/Calibration";
import type { CalibrationInfo } from "../bindings/CalibrationInfo";
import type { KeyAssignment } from "../bindings/KeyAssignment";
import type { KeymapCatalog } from "../bindings/KeymapCatalog";
import type { KeymapLayer } from "../bindings/KeymapLayer";
import type { KeymapState } from "../bindings/KeymapState";
import type { MacroInfo } from "../bindings/MacroInfo";
import type { MacrosState } from "../bindings/MacrosState";
import type { KeyboardSettingsState } from "../bindings/KeyboardSettingsState";
import type { KeyboardSettingsValues } from "../bindings/KeyboardSettingsValues";
import type { SettingsReset } from "../bindings/SettingsReset";
import type { AppFolder } from "../bindings/AppFolder";
import type { BackupExported } from "../bindings/BackupExported";
import type { BackupImported } from "../bindings/BackupImported";
import type { BackupSection } from "../bindings/BackupSection";
import type { BackupSummary } from "../bindings/BackupSummary";
import type { PartLoaded } from "../bindings/PartLoaded";
import type { ProfileInfo } from "../bindings/ProfileInfo";
import type { BackgroundSettings } from "../bindings/BackgroundSettings";
import type { WindowsPage } from "../bindings/WindowsPage";
import type { ProfilePart } from "../bindings/ProfilePart";
import type { ProfileParts } from "../bindings/ProfileParts";
import type { ProfileSaved } from "../bindings/ProfileSaved";
import type { ProfilesState } from "../bindings/ProfilesState";
import type { ScreenItem } from "../bindings/ScreenItem";
import type { TrayTexts } from "../bindings/TrayTexts";
import type { CrashNote } from "../bindings/CrashNote";
import type { IssueKind } from "../bindings/IssueKind";
import type { UnsupportedKeyboard } from "../bindings/UnsupportedKeyboard";
import type { AaReadBack } from "../bindings/AaReadBack";
import type { AaStatus } from "../bindings/AaStatus";
// Generated from Rust by `cargo test` (dto.rs export_mock_geometry).
import ak980Geometry from "../bindings/geometry-ajazz-ak980-pro.json";
import v2ProGeometry from "../bindings/geometry-ajazz-ak980-v2-pro.json";
import mockKeymapCatalog from "../bindings/keymap-catalog.json";
import mockCatalog from "../bindings/lighting-catalog.json";
import { looksLikeReceiver } from "./newFirmware";
import { FF13_LIMITS } from "./offline";

export const inTauri = isTauri();

const outsideApp = (what: string) => new Error(`Keymotion's backend is not available: this page runs outside the app (${what})`);

/** Development builds only: while tools/screenshots/capture.mjs takes the
 *  site's pictures from the real app, its guard refuses the commands that
 *  would write to the keyboard or to other programs' files. The app locks
 *  Tauri's own `invoke`, so every command asks the guard here, and
 *  `__ksGuardHook` tells it this build does. */
type GuardedWindow = Window & { __ksGuard?: { check: (cmd: string) => Error | null }; __ksGuardHook?: boolean };
if (import.meta.env.DEV) (window as GuardedWindow).__ksGuardHook = true;

/** Tauri's `invoke`; outside the app it rejects with a clear error. Use this one, not Tauri's. */
export function invoke<T>(cmd: string, args?: InvokeArgs, options?: InvokeOptions): Promise<T> {
  if (!inTauri) return Promise.reject(outsideApp(cmd));
  if (import.meta.env.DEV) {
    const refused = (window as GuardedWindow).__ksGuard?.check(cmd);
    if (refused) return Promise.reject(refused);
  }
  return tauriInvoke<T>(cmd, args, options);
}

/** Tauri's `listen`; outside the app it rejects with a clear error. Use this one, not Tauri's. */
export function listen<T>(event: EventName, handler: EventCallback<T>): Promise<UnlistenFn> {
  if (!inTauri) return Promise.reject(outsideApp(event));
  return tauriListen<T>(event, handler);
}

const EVENT_KEYBOARDS_CHANGED = "keyboards-changed";

export async function getKeyboards(): Promise<KeyboardInfo[]> {
  if (import.meta.env.DEV && !inTauri) return mockKeyboards();
  return invoke<KeyboardInfo[]>("keyboards");
}

export async function refreshKeyboards(): Promise<void> {
  if (import.meta.env.DEV && !inTauri) return;
  await invoke("refresh_keyboards");
}

export async function getUiEnvironment(): Promise<UiEnvironment> {
  if (import.meta.env.DEV && !inTauri) return { appVersion: "0.1.0-dev", mica: false, osBuild: 0 };
  return invoke<UiEnvironment>("ui_environment");
}

/** Open one of the project's own pages in the browser (the backend opens
 *  nothing else). */
export async function openLink(url: string): Promise<void> {
  if (import.meta.env.DEV && !inTauri) {
    window.open(url, "_blank", "noopener");
    return;
  }
  await invoke("open_link", { url });
}

/** Browser preview of the Microsoft Store build: `?channel=store`. */
export const mockStore = () => new URLSearchParams(location.search).get("channel") === "store";
/** …with the GitHub copy installed beside it: `?channel=store&githubCopy=1`. */
export const mockGithubCopy = () => mockStore() && new URLSearchParams(location.search).get("githubCopy") === "1";

/** Windows' startup settings or the Store's updates page (the Store build). */
export async function openWindowsPage(page: WindowsPage): Promise<void> {
  if (import.meta.env.DEV && !inTauri) {
    console.info("would open", page);
    return;
  }
  await invoke("open_windows_page", { page });
}

export async function setWindowTheme(theme: ThemePreference): Promise<void> {
  if (import.meta.env.DEV && !inTauri) return;
  await invoke("set_window_theme", { theme });
}

// ------------------------------------------------------- closing the app

/** Tell the backend whether closing should ask about unsaved changes. */
export async function setUnsavedFlag(unsaved: boolean): Promise<void> {
  if (import.meta.env.DEV && !inTauri) return;
  await invoke("set_unsaved", { unsaved });
}

/**
 * Called when the user closes the window while changes are unsaved. The
 * handler must acknowledge (done here) or the backend closes anyway.
 */
export async function onCloseRequested(cb: () => void): Promise<UnlistenFn> {
  if (import.meta.env.DEV && !inTauri) {
    // Browser mock: `dispatchEvent(new Event("mock-close-requested"))`
    // stands in for the window's close button.
    const on = () => cb();
    window.addEventListener("mock-close-requested", on);
    return () => window.removeEventListener("mock-close-requested", on);
  }
  return listen("close-requested", () => {
    invoke("ack_close_request").catch(console.error);
    cb();
  });
}

/** Close the window without asking again (after save or discard). */
export async function closeWindow(): Promise<void> {
  if (import.meta.env.DEV && !inTauri) return;
  await invoke("close_window");
}

/** The user stayed after "Quit" in the tray asked about unsaved changes:
 *  closing the window hides it again. */
export async function cancelQuit(): Promise<void> {
  if (import.meta.env.DEV && !inTauri) return;
  await invoke("quit_cancelled");
}

// ------------------------------------------------------- tray and background

/** Browser preview: `?startup=locked` shows a startup turned off in Windows' settings. */
let mockBackground: BackgroundSettings = {
  closeToTray: true,
  startWithWindows: false,
  startTurnedOff: false,
  startLocked: new URLSearchParams(location.search).get("startup") === "locked",
};

/** Keep running in the tray when closed; start with Windows. */
export async function getBackground(): Promise<BackgroundSettings> {
  if (import.meta.env.DEV && !inTauri) return mockBackground;
  return invoke<BackgroundSettings>("background_state");
}

export async function setBackground(settings: BackgroundSettings): Promise<BackgroundSettings> {
  if (import.meta.env.DEV && !inTauri) {
    mockBackground = { ...settings, startTurnedOff: false, startLocked: mockBackground.startLocked };
    return mockBackground;
  }
  return invoke<BackgroundSettings>("background_configure", { settings });
}

/** The tray menu's words and the background notice, in the UI language. */
export async function setTrayTexts(texts: TrayTexts): Promise<void> {
  if (import.meta.env.DEV && !inTauri) return;
  await invoke("tray_texts", { texts });
}

/** Whether the window is on screen (hidden: the app runs in the tray). */
export async function isWindowShown(): Promise<boolean> {
  if (import.meta.env.DEV && !inTauri) return true;
  return invoke<boolean>("window_shown");
}

export async function onWindowShown(cb: (shown: boolean) => void): Promise<UnlistenFn> {
  if (import.meta.env.DEV && !inTauri) return () => {};
  return listen<boolean>("window-shown", (e) => cb(e.payload));
}

/** A profile chosen in the tray menu (its id). */
export async function onTrayProfile(cb: (id: string) => void): Promise<UnlistenFn> {
  if (import.meta.env.DEV && !inTauri) return () => {};
  return listen<string>("tray-profile", (e) => cb(e.payload));
}

export async function onKeyboardsChanged(cb: (k: KeyboardInfo[]) => void): Promise<UnlistenFn> {
  if (import.meta.env.DEV && !inTauri) {
    mockKeyboardListeners.add(cb);
    return () => {
      mockKeyboardListeners.delete(cb);
    };
  }
  return listen<KeyboardInfo[]>(EVENT_KEYBOARDS_CHANGED, (e) => cb(e.payload));
}

// ---------------------------------------------------------------- lighting

export async function getLightingCatalog(): Promise<EffectInfo[]> {
  if (import.meta.env.DEV && !inTauri) return mockCatalog as EffectInfo[];
  return invoke<EffectInfo[]>("lighting_catalog");
}

/** Store a firmware effect on the keyboard (flash write). */
export function applyEffect(request: EffectRequest): Promise<void> {
  return flashWrite(() =>
    import.meta.env.DEV && !inTauri
      ? mockDelay(300).then(() => mockSaved("effect"))
      : serial(() => invoke<void>("apply_effect", { request })),
  );
}

/** Store per-key colours on the keyboard (flash write). */
export function applyPerKey(colors: LedColor[], brightness: number): Promise<void> {
  return flashWrite(() =>
    import.meta.env.DEV && !inTauri
      ? mockDelay(900).then(() => mockSaved("perKey"))
      : serial(() => invoke<void>("apply_per_key", { colors, brightness })),
  );
}

// ----------------------------------------------------------- device safety

/**
 * Asks the user whether to write on firmware nobody tested (lib/safety.ts
 * sets it). `fromUser`: the user's own action asked, not the live mode in
 * the background. Resolves `true` to go ahead.
 */
export type FirmwareGate = (version: string, fromUser: boolean) => Promise<boolean>;
let firmwareGate: FirmwareGate = () => Promise.resolve(false);

export function setFirmwareGate(gate: FirmwareGate) {
  firmwareGate = gate;
}

const UNTESTED = /untested keyboard firmware (\S+)/i;

/**
 * Run a write to the keyboard's memory. On untested firmware the backend
 * refuses the first write of a session; the user is asked here, outside
 * the serial queue so live previews keep going, and the write goes again
 * if they continue.
 */
export async function flashWrite<T>(run: () => Promise<T>): Promise<T> {
  try {
    if (import.meta.env.DEV && !inTauri) mockFirmwareCheck();
    return await run();
  } catch (e) {
    const version = (e instanceof Error ? e.message : String(e)).match(UNTESTED)?.[1];
    if (!version) throw e;
    if (!(await firmwareGate(version, true))) throw new Error("write cancelled by the user", { cause: e });
    return run();
  }
}

/** Allow writes on this untested firmware version until the app closes. */
export async function confirmFirmware(version: string): Promise<void> {
  if (import.meta.env.DEV && !inTauri) {
    mockConfirmedFirmware = version;
    return;
  }
  await invoke("confirm_firmware", { firmware: version });
}

/**
 * The untested firmware version the clock sync on connect waits on, if any
 * (its question may have gone out before the window was ready).
 */
export async function getFirmwareQuestion(): Promise<string | null> {
  if (import.meta.env.DEV && !inTauri) {
    // `?fw=1.07&clock=wait` plays the clock sync waiting at start-up.
    const fw = mockFirmware();
    return new URLSearchParams(location.search).get("clock") === "wait" && fw !== "1.06" ? fw : null;
  }
  return invoke<string | null>("firmware_question");
}

/** A write was refused for untested firmware (also from the live mode or the clock sync). */
export async function onFirmwareUnverified(cb: (version: string) => void): Promise<UnlistenFn> {
  if (import.meta.env.DEV && !inTauri) return () => {};
  return listen<string>("firmware-unverified", (e) => cb(e.payload));
}

/** Settings files that could not be read and went back to their defaults. */
export async function getSettingsResets(): Promise<SettingsReset[]> {
  if (import.meta.env.DEV && !inTauri) {
    // `?reset=keymap,macros` shows the notice in the browser.
    const names = new URLSearchParams(location.search).get("reset");
    return names ? names.split(",").map((n) => ({ file: `${n}.json`, backup: `${n}.json.bak-20261111-120000` })) : [];
  }
  return invoke<SettingsReset[]>("settings_resets");
}

/** The notice about the resets was shown; it does not come back. */
export async function dismissSettingsResets(): Promise<void> {
  if (import.meta.env.DEV && !inTauri) return;
  await invoke("dismiss_settings_resets");
}

// Browser-only: `?fw=1.07` plays a keyboard on untested firmware.
const mockFirmware = () => new URLSearchParams(location.search).get("fw") ?? "1.06";
let mockConfirmedFirmware: string | null = null;
function mockFirmwareCheck() {
  const fw = mockFirmware();
  if (fw !== "1.06" && fw !== mockConfirmedFirmware) throw new Error(`untested keyboard firmware ${fw}`);
}

// Tauri dispatches IPC calls concurrently, so two quick calls can arrive in
// the wrong order (seen 2026-11-10: mirror on → off → on arrived as
// on, on, off). Stateful commands therefore go through one serial queue.
let queue: Promise<unknown> = Promise.resolve();
function serial<T>(task: () => Promise<T>): Promise<T> {
  const run = queue.then(task, task);
  queue = run.catch(() => undefined);
  return run;
}

// Live frames: only the newest pending frame is sent.
let pendingFrame: { colors: LedColor[] | null; brightness: number } | null = null;
let frameInFlight = false;

/**
 * RAM-only live frame in screen colours; `null` stops the stream and the
 * keyboard reverts. `brightness` (0–5) dims after calibration with the
 * firmware's own brightness scale, so the preview matches the saved design.
 */
export function setLiveFrame(colors: LedColor[] | null, brightness = 5): Promise<void> {
  if (import.meta.env.DEV && !inTauri) return Promise.resolve();
  pendingFrame = { colors, brightness };
  if (frameInFlight) return Promise.resolve();
  frameInFlight = true;
  return serial(async () => {
    try {
      while (pendingFrame) {
        const next = pendingFrame;
        pendingFrame = null;
        await invoke("set_live_frame", { colors: next.colors, brightness: next.brightness });
      }
    } finally {
      frameInFlight = false;
    }
  });
}

/**
 * Ask the backend to mirror the colours shown on the keyboard. `hint` is
 * what the app last saved there; it resolves the read-back's red channel.
 */
export function setMirror(enabled: boolean, hint: MirrorHint | null = null): Promise<void> {
  if (import.meta.env.DEV && !inTauri) {
    if (enabled && hint) mockMirrorListener?.(mockMirrorColors(hint));
    return Promise.resolve();
  }
  return serial(() => invoke<void>("set_mirror", { enabled, hint }));
}

export async function onMirror(cb: (colors: LedColor[]) => void): Promise<UnlistenFn> {
  if (import.meta.env.DEV && !inTauri) {
    mockMirrorListener = cb;
    return () => {
      if (mockMirrorListener === cb) mockMirrorListener = null;
    };
  }
  return listen<LedColor[]>("lighting-mirror", (e) => cb(e.payload));
}

// Browser mock: the mirror reports what was last saved, as the keyboard
// would (a single-colour effect on every key, a rainbow across the board for
// the others, a per-key design as saved), so previews and screenshots show
// lit keys.
let mockMirrorListener: ((colors: LedColor[]) => void) | null = null;

function mockMirrorColors(hint: MirrorHint): LedColor[] {
  const scale = Math.max(0, Math.min(5, hint.brightness)) / 5;
  const dim = (c: LedColor): LedColor => ({
    led: c.led,
    r: Math.round(c.r * scale),
    g: Math.round(c.g * scale),
    b: Math.round(c.b * scale),
  });
  if (hint.keys) return hint.keys.map(dim);
  const keys = ak980Geometry.keys;
  if (hint.color) {
    const n = Number.parseInt(hint.color.slice(1), 16);
    return keys.map((k) => dim({ led: k.led, r: (n >> 16) & 255, g: (n >> 8) & 255, b: n & 255 }));
  }
  return keys.map((k) => {
    // Hue by position, full saturation: the rainbow most effects start with.
    const h = ((k.x / ak980Geometry.width) * 360) % 360;
    const f = (o: number) => {
      const t = (o + h / 60) % 6;
      return Math.round(255 * (1 - Math.max(0, Math.min(1, Math.min(t, 4 - t)))));
    };
    return dim({ led: k.led, r: f(5), g: f(3), b: f(1) });
  });
}

// Browser-only stand-in for the keyboard clock state.
let mockClock: ClockStatus = { autoSync: true, lastSyncMs: Date.now() - 3 * 60_000 };

/** Keyboard clock sync state. */
export function getClockStatus(): Promise<ClockStatus> {
  if (import.meta.env.DEV && !inTauri) return Promise.resolve(mockClock);
  return invoke<ClockStatus>("clock_status");
}

/**
 * Set the keyboard clock to the PC's local time now (USB only). On untested
 * firmware it waits for the user's go-ahead, like a save (flashWrite).
 */
export function syncClock(): Promise<ClockStatus> {
  return flashWrite(async () => {
    if (import.meta.env.DEV && !inTauri) {
      await mockDelay(300);
      return (mockClock = { ...mockClock, lastSyncMs: Date.now() });
    }
    return serial(() => invoke<ClockStatus>("sync_clock"));
  });
}

/** Turn automatic clock sync (on USB connect, at most once a day) on or off. */
export function setClockAuto(enabled: boolean): Promise<ClockStatus> {
  if (import.meta.env.DEV && !inTauri) return Promise.resolve((mockClock = { ...mockClock, autoSync: enabled }));
  return serial(() => invoke<ClockStatus>("set_clock_auto", { enabled }));
}

/** Clock state changes, including automatic syncs in the background. */
export async function onClockChanged(cb: (status: ClockStatus) => void): Promise<UnlistenFn> {
  if (import.meta.env.DEV && !inTauri) return () => {};
  return listen<ClockStatus>("clock-changed", (e) => cb(e.payload));
}

// ------------------------------------------------------------------ keymap

export async function getKeymapCatalog(): Promise<KeymapCatalog> {
  if (import.meta.env.DEV && !inTauri) return mockKeymapCatalog as KeymapCatalog;
  return invoke<KeymapCatalog>("keymap_catalog");
}

// Browser-only stand-in for the app's keymap record.
let mockKeymap: KeymapState = {
  base: { assignments: [], writtenMs: null, fixed: [], builtin: [], pinned: [] },
  fn: { assignments: [], writtenMs: null, fixed: [], builtin: [], pinned: [] },
  readMs: null,
  source: null,
};

/** The stand-in AA keyboard's `source` (`&aa=stale` makes saves see
 *  another one). */
const mockSource = "mock";

/** `?mock=aa769` or `aa8802`: the keyboard reports its keymap and macros;
 *  with `&aa=elsewhere`, B and macro M2 were set in AJAZZ's tool. */
function mockAaRecords<T extends KeymapState | MacrosState>(state: T, fixed: (s: T) => T): T {
  if (!mockAa()) return state;
  const flags = new Set((new URLSearchParams(location.search).get("aa") ?? "").split(","));
  const read = { ...state, readMs: Date.now() - 4 * 60_000, source: flags.has("stale") ? "stale" : mockSource };
  return flags.has("elsewhere") ? fixed(read) : read;
}

/**
 * The keymap of the keyboards with this record id (`KeyboardInfo.recordId`):
 * what the app last wrote ("04 xx", which can't report its keymap; layers
 * never written are the factory default), or what the keyboard itself
 * holds ("AA", `readMs`).
 */
export function getKeymapState(recordId: string): Promise<KeymapState> {
  if (import.meta.env.DEV && !inTauri) {
    const b = mockKeyboards()[0]?.geometry?.keys.find((k) => k.id === "b")?.led;
    const space = mockKeyboards()[0]?.geometry?.keys.find((k) => k.id === "space")?.led;
    return Promise.resolve(
      mockAaRecords(mockKeymap, (s) => ({
        ...s,
        base: { ...s.base, fixed: b === undefined ? [] : [b] },
        fn: { ...s.fn, builtin: space === undefined ? [] : [space] },
      })),
    );
  }
  return invoke<KeymapState>("keymap_state", { recordId });
}

/**
 * Write one whole keymap layer (flash write); keys not listed go back to
 * the default. Resolves with the app's updated record. `base`: the
 * record's `source` the change was made against ("AA": refused when the
 * keys changed on the keyboard since; `null` for the "04 xx" family).
 */
export function applyKeymap(layer: KeymapLayer, assignments: KeyAssignment[], base: string | null): Promise<KeymapState> {
  return flashWrite(async () => {
    if (import.meta.env.DEV && !inTauri) {
      await mockDelay(700);
      if (base !== null && base !== mockSource) {
        throw new Error("the keyboard's keys changed in another program since Keymotion read them; nothing was written");
      }
      mockKeymap = { ...mockKeymap, [layer]: { assignments, writtenMs: Date.now(), fixed: [], builtin: [], pinned: [] } };
      mockSaved("keymap");
      return getKeymapState("");
    }
    return serial(() => invoke<KeymapState>("apply_keymap", { layer, assignments, base }));
  });
}

/**
 * Record the keyboard behind the 2.4 GHz receiver as using its factory key
 * layout: both layers all-default and `writtenMs` now, with nothing sent to
 * the keyboard (the user confirmed it was never remapped, or was reset).
 * Resolves with the app's new record; the pending save can then go.
 */
export function assumeFactoryKeymap(): Promise<KeymapState> {
  if (import.meta.env.DEV && !inTauri) {
    const empty = (): KeymapState["base"] => ({ assignments: [], writtenMs: Date.now(), fixed: [], builtin: [], pinned: [] });
    mockKeymap = { ...mockKeymap, base: empty(), fn: empty() };
    return Promise.resolve(mockKeymap);
  }
  return invoke<KeymapState>("assume_factory_keymap");
}

// ------------------------------------------------------------------ macros
// Browser-only stand-in for the app's macro record.
let mockMacros: MacrosState = {
  slots: [],
  writtenMs: null,
  budget: 0xa8c,
  maxSlots: 100,
  minDelayMs: 10,
  maxName: 40,
  fixed: [],
  readMs: null,
  source: null,
};

/** The macros of the keyboards with this record id
 *  (`KeyboardInfo.recordId`), with the keyboard's limits: what the app last
 *  wrote ("04 xx"), or what the keyboard itself holds ("AA", `readMs`). */
export function getMacrosState(recordId: string): Promise<MacrosState> {
  if (import.meta.env.DEV && !inTauri) {
    return Promise.resolve(mockAaRecords(mockMacros, (s) => ({ ...s, fixed: [{ slot: 1, steps: 6 }] })));
  }
  return invoke<MacrosState>("macros_state", { recordId });
}

/**
 * Write every macro (flash write); slot `i` is macro `i`, `null` leaves a
 * slot unused. Resolves with the app's updated record. `base`: as for
 * `applyKeymap`.
 */
export function applyMacros(slots: (MacroInfo | null)[], base: string | null): Promise<MacrosState> {
  return flashWrite(async () => {
    if (import.meta.env.DEV && !inTauri) {
      await mockDelay(600);
      if (base !== null && base !== mockSource) {
        throw new Error("the keyboard's macros changed in another program since Keymotion read them; nothing was written");
      }
      while (slots.length && slots[slots.length - 1] === null) slots = slots.slice(0, -1);
      mockMacros = { ...mockMacros, slots, writtenMs: Date.now() };
      mockSaved("macros");
      return getMacrosState("");
    }
    return serial(() => invoke<MacrosState>("apply_macros", { slots, base }));
  });
}

// ------------------------------------------------------- keyboard settings

/** Browser preview only: AJAZZ's defaults, marked unconfirmed. */
const MOCK_KEYBOARD_SETTINGS: KeyboardSettingsState = {
  fnSwitch: 0,
  sleepTime: 2,
  keyRespondtime: 2,
  locks: [false, false, false],
  writtenMs: null,
  source: "assumed-default",
};

/**
 * The keyboard's own options as this app last sent them, or AJAZZ's
 * defaults marked unconfirmed (`KeyboardSettingsState.source`). The
 * keyboard has no read-back, so this record is all the app knows.
 */
export function getKeyboardSettings(recordId: string): Promise<KeyboardSettingsState> {
  if (import.meta.env.DEV && !inTauri) {
    return Promise.resolve({
      ...MOCK_KEYBOARD_SETTINGS,
      locks: [MOCK_KEYBOARD_SETTINGS.locks[0], MOCK_KEYBOARD_SETTINGS.locks[1], MOCK_KEYBOARD_SETTINGS.locks[2]],
    });
  }
  return invoke<KeyboardSettingsState>("keyboard_settings_state", { recordId });
}

/**
 * Store the keyboard's options over the 2.4 GHz receiver: one stored write
 * for all six values. Refused on the cable (its frame is not verified yet).
 * Nothing is sent when the record already matches, and the record changes
 * only after the keyboard's echo.
 */
export function applyKeyboardSettings(settings: KeyboardSettingsValues): Promise<KeyboardSettingsState> {
  return flashWrite(() =>
    serial(() => {
      if (import.meta.env.DEV && !inTauri) {
        return Promise.resolve<KeyboardSettingsState>({
          ...settings,
          writtenMs: Date.now(),
          source: "keymotion",
        });
      }
      return invoke<KeyboardSettingsState>("apply_keyboard_settings", { settings });
    }),
  );
}

// ------------------------------------------------------------- calibration

const MOCK_CALIBRATION: CalibrationInfo = {
  current: { gamma: [2.2, 2.2, 2.2], gain: [1, 1, 1] },
  factory: { gamma: [2.2, 2.2, 2.2], gain: [1, 1, 1] },
  gammaMin: 1,
  gammaMax: 3,
};

export async function getCalibration(): Promise<CalibrationInfo> {
  if (import.meta.env.DEV && !inTauri) return MOCK_CALIBRATION;
  return invoke<CalibrationInfo>("calibration");
}

// Previews while a slider moves: only the newest value is sent.
let pendingCalibration: Calibration | null = null;
let calibrationInFlight = false;

/**
 * Use `calibration` at once. With `persist` it is also saved to disk and
 * the promise reports whether saving worked; previews are coalesced.
 */
export function setCalibration(calibration: Calibration, persist: boolean): Promise<void> {
  if (import.meta.env.DEV && !inTauri) return persist ? mockDelay(120) : Promise.resolve();
  if (persist) return serial(() => invoke<void>("set_calibration", { calibration, persist: true }));
  pendingCalibration = calibration;
  if (calibrationInFlight) return Promise.resolve();
  calibrationInFlight = true;
  return serial(async () => {
    try {
      while (pendingCalibration) {
        const next = pendingCalibration;
        pendingCalibration = null;
        await invoke("set_calibration", { calibration: next, persist: false });
      }
    } finally {
      calibrationInFlight = false;
    }
  });
}

// ---------------------------------------------------- data and diagnostics

/** The Lighting page's saved state (lighting.ts owns the fields); `null` when none was saved yet. */
export async function lightingLoad(): Promise<Record<string, unknown> | null> {
  if (import.meta.env.DEV && !inTauri) {
    try {
      const raw = localStorage.getItem(MOCK_LIGHTING);
      return raw ? (JSON.parse(raw) as Record<string, unknown>) : null;
    } catch {
      return null;
    }
  }
  return invoke<Record<string, unknown> | null>("lighting_state");
}

export async function lightingSave(state: Record<string, unknown>): Promise<void> {
  if (import.meta.env.DEV && !inTauri) {
    try {
      localStorage.setItem(MOCK_LIGHTING, JSON.stringify(state));
    } catch {
      /* browser preview only */
    }
    return;
  }
  await invoke("lighting_save", { state });
}

const MOCK_LIGHTING = "ks.mock.lighting";

/** Put a UI failure into the app's log (the backend removes addresses). */
export function logUiError(message: string): Promise<void> {
  if (import.meta.env.DEV && !inTauri) return Promise.resolve();
  return invoke<void>("log_ui_error", { message }).catch(() => undefined);
}

/** The diagnostics report as plain text (versions, keyboards, last log
 *  lines). A problem report passes what happened (`context`) for the top. */
export async function getDiagnostics(language: string, context?: string): Promise<string> {
  if (import.meta.env.DEV && !inTauri) {
    // Shaped like the real report (app/src-tauri/src/diagnostics.rs), with
    // made-up values, so previews and screenshots look right.
    await mockDelay(150);
    const what = context ? `\n\nWhat happened:\n  ${context.split("\n").join("\n  ")}` : "";
    // `?mock=aa769` or `aa8802`: the "AA" keyboard's section, as the
    // simulator gives it (app/src-tauri/src/aa.rs `AaDriver::diagnostics`).
    const aa = mockAa();
    const saved = (Object.keys(mockReadBack) as (keyof AaReadBack)[]).filter((k) => mockReadBack[k] !== null);
    const names: Record<keyof AaReadBack, string> = {
      effect: "effect",
      perKey: "per-key colours",
      keymap: "keymap",
      macros: "macros",
      restore: "restore",
    };
    const aaSection = aa
      ? [
          "",
          '"AA" keyboard:',
          `  ${aa.modelId}.aa on USB ${aa.pid}, firmware ${aa.firmware}`,
          `  parsed: vid 0C45 pid ${aa.pid} version ${aa.release} product ${aa.productCode.toString(16).toUpperCase().padStart(4, "0")} work mode 0 battery 100 charge 2 macro space 3072 tft frames 146`,
          "  effect (0x13, 16 bytes, full, 10 non-zero): 01 FF FF FF FF 00 00 00 01 05 03 00 00 00 AA 55 = mode 1, colour FF FF FF, colour mode 1, brightness 5, speed 3, direction 0",
          "  per-key table (0x14, 512 bytes, full, 129 non-zero): 128 entries, 1 all zero; byte 0 = its index in 128 of 128 entries",
          "  full read: done, passed the sanity check",
          "  writes: allowed",
          `  saves read back as written since connected: ${saved.map((k) => names[k]).join(", ") || "none yet"}`,
          "  unexpected replies: 0, resets reported: 0, another program suspected: false",
          `  backup: ${mockAaBackupFile(aa)}`,
        ]
      : [];
    const keyboard = aa
      ? `  ${aa.name} (${aa.modelId}), usb, firmware ${aa.firmware}, product "${aa.product}"`
      : '  AJAZZ AK980 PRO (ajazz-ak980-pro), usb, firmware 1.06, product "AK980 PRO"';
    return [
      "Keymotion diagnostics",
      `Created: ${new Date().toISOString().replace(/\.\d{3}Z$/, "Z")}`,
      "App version: 0.1.0",
      "Windows: Windows 11 Home 25H2 (build 26200.7171)",
      "WebView2: 142.0.3595.80",
      `UI language: ${language}${what}`,
      "",
      "Keyboards:",
      keyboard,
      ...aaSection,
      "",
      "Data files:",
      "  lighting.json (2.1 KB)",
      "  settings.json (1.4 KB)",
      "",
      "Last 3 log lines (addresses and user names removed):",
      "2026-11-12T10:14:58Z  INFO keyboard connected model=ajazz-ak980-pro connection=usb",
      "2026-11-12T10:15:02Z  INFO lighting saved mode=wave brightness=4",
      "2026-11-12T10:15:40Z  INFO clock set",
      "",
    ].join("\n");
  }
  return invoke<string>("diagnostics_report", { language, context: context ?? null });
}

// ------------------------------------------------------- reporting problems

const ISSUE_PAGE = "https://github.com/cebersaban44-rgb/keymotion/issues/new";

/** Open a new issue on the project's GitHub page with its form; the title
 *  and (for a keyboard) the model are filled in. */
export async function openIssue(kind: IssueKind, title: string, model?: string): Promise<void> {
  if (import.meta.env.DEV && !inTauri) {
    const q = new URLSearchParams({ template: `${kind}.yml` });
    if (title.trim()) q.set("title", title.trim());
    if (model?.trim()) q.set("model", model.trim());
    window.open(`${ISSUE_PAGE}?${q}`, "_blank", "noopener");
    return;
  }
  await invoke("open_issue", { kind, title, model: model ?? null });
}

/** The newest crash note from an earlier run not offered yet. */
export async function crashPending(): Promise<CrashNote | null> {
  if (import.meta.env.DEV && !inTauri) {
    if (!new URLSearchParams(location.search).has("crash")) return null;
    return {
      name: "crash-2026-11-12-101500.txt",
      text: "Crash note\nVersion: 0.1.0-dev\nTime: 2026-11-12T10:15:00+03:00\nThread: device-actor\nLocation: src\\device.rs:812:9\nMessage: browser preview crash\n",
    };
  }
  return invoke<CrashNote | null>("crash_pending");
}

/** The crash note `name` was offered: it isn't again. */
export async function crashSeen(name: string): Promise<void> {
  if (import.meta.env.DEV && !inTauri) return;
  await invoke("crash_seen", { name });
}

const MOCK_UNSUPPORTED: UnsupportedKeyboard[] = [{ id: "0C45:8009:usb", name: "SONiX AK820 PRO" }];
/** `?unsupported=receiver`: a 2.4 GHz receiver Keymotion doesn't take
 *  (another maker's, or AJAZZ's with a name that doesn't say AK980 PRO). */
const MOCK_RECEIVER: UnsupportedKeyboard[] = [{ id: "0C45:FEFC:usb", name: "HS USB Dongle" }];
/** An AK980 PRO the backend doesn't take, and no supported keyboard:
 *  `?mock=newfw` on an AJAZZ firmware Keymotion doesn't know yet, as
 *  0C45:8029 with the new firmware's screen channel (usage page 0xFF67);
 *  `?mock=old-8009` on the old firmware but not taken (no 0xFF67: the
 *  generic card). Firmware 769 (3.01) and the AK980 V2 PRO are supported
 *  keyboards now: `?mock=aa769`, `?mock=aa8802`. */
const MOCK_AK980: Record<string, { id: string; release: string; pages: string[] }> = {
  newfw: { id: "0C45:8029:usb", release: "0302", pages: ["0001", "000C", "FF67", "FF68"] },
  "old-8009": { id: "0C45:8009:usb", release: "0106", pages: ["0001", "000C", "FF13"] },
};
const mockAk980 = () => MOCK_AK980[new URLSearchParams(location.search).get("mock") ?? ""];

/** Keyboards that look like SONiX or AJAZZ ones but aren't supported yet. */
export async function getUnsupportedKeyboards(): Promise<UnsupportedKeyboard[]> {
  if (import.meta.env.DEV && !inTauri) {
    const ak980 = mockAk980();
    if (ak980) return [{ id: ak980.id, name: "AK980 PRO" }];
    const q = new URLSearchParams(location.search);
    if (q.get("unsupported") === "receiver") return MOCK_RECEIVER;
    return q.has("unsupported") ? MOCK_UNSUPPORTED : [];
  }
  return invoke<UnsupportedKeyboard[]>("unsupported_keyboards");
}

export async function onUnsupportedChanged(cb: (list: UnsupportedKeyboard[]) => void): Promise<UnlistenFn> {
  if (import.meta.env.DEV && !inTauri) return () => {};
  return listen<UnsupportedKeyboard[]>("unsupported-keyboards-changed", (e) => cb(e.payload));
}

/** A support request for an unsupported keyboard: versions, its ids, names
 *  and HID descriptions (read from Windows, nothing is sent to it). */
export async function unsupportedReport(id: string): Promise<string> {
  if (import.meta.env.DEV && !inTauri) {
    await mockDelay(200);
    const ak980 = mockAk980();
    if (ak980 && id === ak980.id) {
      const [vid, pid] = id.split(":");
      const pages = ak980.pages.map((p, i) => `  ${i + 1}. usage page 0x${p}, usage 0x0001, interface ${i}`);
      return `Keymotion keyboard support request\nApp version: 0.1.0-dev\n\nKeyboard: AK980 PRO\nMaker: SONiX\nUSB ids: VID ${vid}, PID ${pid}, release 0x${ak980.release}\nConnection: USB\n\nCollections (${pages.length}):\n${pages.join("\n")}\n`;
    }
    const receiver = MOCK_RECEIVER.find((k) => k.id === id);
    if (receiver) {
      // As the backend notes it (diagnostics.rs `keyboard_details`).
      const [vid, pid] = id.split(":");
      const note = looksLikeReceiver(receiver) ? " (looks like a 2.4 GHz receiver)" : "";
      return `Keymotion keyboard support request\nApp version: 0.1.0-dev\nWindows: Windows 11 Home 25H2 (build 26200.7171)\n\nKeyboard: ${receiver.name}${note}\nMaker: SONiX\nUSB ids: VID ${vid}, PID ${pid}, release 0x0100\nConnection: USB\n\nCollections (2):\n  1. usage page 0x0001, usage 0x0006 (keyboard), interface 0\n     descriptor, 4 bytes:\n     05 01 09 06\n  2. usage page 0x000C, usage 0x0001, interface 1\n     descriptor, 4 bytes:\n     05 0C 09 01\n`;
    }
    return `Keymotion keyboard support request\nApp version: 0.1.0-dev\n\nKeyboard: SONiX AK820 PRO\nUSB ids: ${id}\n\nCollections (1):\n  1. usage page 0x0001, usage 0x0006 (keyboard)\n     descriptor, 4 bytes:\n     05 01 09 06\n`;
  }
  return invoke<string>("unsupported_report", { id });
}

/** Open the app's log or data folder in Explorer. */
export async function openFolder(folder: AppFolder): Promise<void> {
  if (import.meta.env.DEV && !inTauri) return;
  await invoke("open_folder", { folder });
}

/**
 * Write a backup file into the Downloads folder. Calendar addresses go in
 * only with `withAddresses`. In the browser preview the file downloads.
 */
export async function exportBackup(withAddresses: boolean, fileName: string): Promise<BackupExported> {
  if (import.meta.env.DEV && !inTauri) {
    const lighting = await lightingLoad();
    const backup = { kind: "kb-backup", version: 1, createdMs: Date.now(), appVersion: "0.1.0-dev", lighting };
    const url = URL.createObjectURL(new Blob([JSON.stringify(backup, null, 2)], { type: "application/json" }));
    const a = Object.assign(document.createElement("a"), { href: url, download: `${fileName}.json` });
    a.click();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
    return { file: `${fileName}.json`, inDownloads: true };
  }
  return invoke<BackupExported>("backup_export", { withAddresses, fileName });
}

/** Show the last exported file in Explorer. */
export async function revealExport(): Promise<void> {
  if (import.meta.env.DEV && !inTauri) return;
  await invoke("backup_reveal");
}

// Browser-only stand-in for the backup waiting to be imported.
let mockPending: Record<string, unknown> | null = null;

/** Read and check a backup file; it waits for `importBackup`. Nothing changes yet. */
export async function inspectBackup(bytes: ArrayBuffer): Promise<BackupSummary> {
  if (import.meta.env.DEV && !inTauri) return mockInspect(bytes);
  return invoke<BackupSummary>("backup_inspect", bytes);
}

/** Restore the chosen parts of the inspected backup. Nothing is written to the keyboard. */
export async function importBackup(sections: BackupSection[]): Promise<BackupImported> {
  if (import.meta.env.DEV && !inTauri) {
    await mockDelay(300);
    const lighting = mockPending?.lighting;
    if (sections.includes("lighting") && lighting && typeof lighting === "object") {
      const local = (await lightingLoad()) ?? {};
      const tab = (lighting as Record<string, unknown>).tab;
      await lightingSave({
        ...(lighting as Record<string, unknown>),
        appliedEffect: local.appliedEffect ?? null,
        savedPerKey: local.savedPerKey ?? null,
        draft: tab === "per-key" ? "per-key" : "effect",
      });
    }
    mockPending = null;
    return { keymaps: [], macros: [], failed: [], skipped: 0 };
  }
  return invoke<BackupImported>("backup_import", { sections });
}

/** Forget the inspected backup. */
export async function cancelImport(): Promise<void> {
  if (import.meta.env.DEV && !inTauri) {
    mockPending = null;
    return;
  }
  await invoke("backup_cancel");
}

/** Browser preview: the same checks and counts as backup.rs, roughly. */
async function mockInspect(bytes: ArrayBuffer): Promise<BackupSummary> {
  await mockDelay(200);
  let b: Record<string, unknown>;
  try {
    b = JSON.parse(new TextDecoder().decode(bytes).replace(/^\uFEFF/, "")) as Record<string, unknown>;
  } catch {
    throw new Error("not a backup");
  }
  if (!b || b.kind !== "kb-backup") throw new Error("not a backup");
  if (typeof b.version !== "number") throw new Error("backup damaged");
  if (b.version > 1) throw new Error("backup from a newer version");
  const sections: BackupSummary["sections"] = [];
  const list = (v: unknown, key: string) => {
    const x = v && typeof v === "object" ? (v as Record<string, unknown>)[key] : undefined;
    return Array.isArray(x) ? x.length : 0;
  };
  // Keymaps and macros count only when something was written (as in Rust).
  const models = (v: unknown) =>
    Object.values(((v ?? {}) as { models?: Record<string, Record<string, unknown>> }).models ?? {});
  const written = (l: unknown) => !!l && typeof l === "object" && (l as { writtenMs?: unknown }).writtenMs != null;
  const layers = models(b.keymaps).flatMap((m) => [m.base, m.fn]).filter(written).length;
  const macroModels = models(b.macros);
  if (b.lighting) sections.push({ section: "lighting", count: 0 });
  if (layers > 0) sections.push({ section: "keymap", count: layers });
  if (macroModels.some(written)) {
    const count = macroModels.reduce((n, m) => n + (Array.isArray(m.slots) ? m.slots.filter(Boolean).length : 0), 0);
    sections.push({ section: "macros", count });
  }
  if (list(b.keyboardSettings, "models")) {
    sections.push({ section: "keyboard-settings", count: list(b.keyboardSettings, "models") });
  }
  if (list(b.screen, "items")) sections.push({ section: "screen", count: list(b.screen, "items") });
  if (b.calibration) sections.push({ section: "calibration", count: 0 });
  if (b.clock) sections.push({ section: "clock", count: 0 });
  if (b.pomodoro) sections.push({ section: "focus", count: 0 });
  if (b.gauges) sections.push({ section: "gauges", count: 0 });
  if (b.music) sections.push({ section: "music", count: 0 });
  if (b.reminders) sections.push({ section: "reminders", count: list(b.reminders, "reminders") });
  if (b.calendar) sections.push({ section: "calendar", count: list(b.calendar, "sources") });
  if (list(b.profiles, "profiles")) sections.push({ section: "profiles", count: list(b.profiles, "profiles") });
  mockPending = b;
  return {
    createdMs: typeof b.createdMs === "number" ? b.createdMs : 0,
    appVersion: typeof b.appVersion === "string" ? b.appVersion : "",
    sections,
    screenNew: list(b.screen, "items"),
  };
}

// ---------------------------------------------------------------- profiles

/** The profiles for the keyboard of `modelId`: which one it has, what loading each would write. */
export async function getProfiles(modelId: string): Promise<ProfilesState> {
  if (import.meta.env.DEV && !inTauri) return mockProfilesState(modelId);
  return invoke<ProfilesState>("profiles_state", { modelId });
}

/** A new profile from what this computer recorded as saved on the keyboard (not the editors' drafts). */
export async function createProfile(modelId: string, name: string, parts: ProfileParts): Promise<ProfileSaved> {
  if (import.meta.env.DEV && !inTauri) return mockCreateProfile(modelId, name, parts);
  return invoke<ProfileSaved>("profiles_create", { modelId, name, parts });
}

/** The profile's own parts from what the keyboard has now. */
export async function updateProfile(modelId: string, id: string): Promise<void> {
  if (import.meta.env.DEV && !inTauri) return mockUpdateProfile(modelId, id);
  await invoke("profiles_update", { modelId, id });
}

export async function renameProfile(id: string, name: string): Promise<void> {
  if (import.meta.env.DEV && !inTauri) return mockChange(id, (list, p) => {
    if (mockNameTaken(list, name, id)) throw new Error("profile name taken");
    p.name = name.trim().slice(0, 40);
  });
  await invoke("profiles_rename", { id, name });
}

/** A copy named `name` (made unique when taken). */
export async function duplicateProfile(id: string, name: string): Promise<ProfileSaved> {
  if (import.meta.env.DEV && !inTauri) {
    const source = id === MOCK_DEFAULT.id ? MOCK_DEFAULT : mockProfiles().find((p) => p.id === id);
    if (!source) throw new Error("unknown profile");
    return mockAdd({ ...structuredClone(source), name });
  }
  return invoke<ProfileSaved>("profiles_duplicate", { id, name });
}

export async function deleteProfile(id: string): Promise<void> {
  if (import.meta.env.DEV && !inTauri) {
    if (!mockProfiles().some((p) => p.id === id)) throw new Error("unknown profile");
    saveMockProfiles(mockProfiles().filter((p) => p.id !== id));
    return;
  }
  await invoke("profiles_delete", { id });
}

/** Write one profile to a file in the Downloads folder (its screen picture with it). */
export async function exportProfile(id: string, fileName: string): Promise<BackupExported> {
  if (import.meta.env.DEV && !inTauri) {
    const p = mockProfiles().find((x) => x.id === id);
    if (!p) throw new Error("unknown profile");
    const profile = { name: p.name, lighting: p.lighting, keymap: p.keymap, macros: p.macros, screen: p.screen };
    const file = { kind: "keymotion-profile", version: 1, createdMs: Date.now(), appVersion: "0.1.0-dev", profile };
    const url = URL.createObjectURL(new Blob([JSON.stringify(file, null, 2)], { type: "application/json" }));
    const a = Object.assign(document.createElement("a"), { href: url, download: `${fileName}.json` });
    a.click();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
    return { file: `${fileName}.json`, inDownloads: true };
  }
  return invoke<BackupExported>("profiles_export", { id, fileName });
}

/** Add the profile in a file; it is checked whole first. */
export async function importProfile(bytes: ArrayBuffer): Promise<ProfileSaved> {
  if (import.meta.env.DEV && !inTauri) return mockImportProfile(bytes);
  return invoke<ProfileSaved>("profiles_import", bytes);
}

/**
 * Put one part of a profile on the keyboard (flash writes), unless it has
 * it already. The screen part is a library upload (`useScreen`).
 */
export function loadProfilePart(modelId: string, id: string, part: ProfilePart): Promise<PartLoaded> {
  return flashWrite(() =>
    import.meta.env.DEV && !inTauri
      ? mockLoadProfilePart(modelId, id, part)
      : serial(() => invoke<PartLoaded>("profiles_load", { modelId, id, part })),
  );
}

// Browser-only stand-in for profiles.rs: profiles in local storage, the
// keyboard's records from the mocks above. `?failPart=keymap` makes that
// part of a load fail, as another program on the keyboard would.

type MockLighting =
  | ({ kind: "effect" } & EffectRequest)
  | { kind: "per-key"; colors: Record<string, string>; brightness: number };

interface MockProfile {
  id: string;
  name: string;
  createdMs: number;
  updatedMs: number;
  lighting: MockLighting | null;
  keymap: { base: KeyAssignment[]; fn: KeyAssignment[] } | null;
  macros: (MacroInfo | null)[] | null;
  screen: { id: string; name: string } | null;
}

interface MockCurrent {
  lighting: MockLighting | null;
  keymap: { base: KeyAssignment[]; fn: KeyAssignment[] };
  macros: (MacroInfo | null)[];
  screen: { id: string; name: string } | null;
}

const MOCK_PROFILES = "ks.mock.profiles";
const MOCK_DEFAULT: MockProfile = {
  id: "default",
  name: "",
  createdMs: 0,
  updatedMs: 0,
  lighting: { kind: "effect", mode: 11, color: "#ff0000", rainbow: true, brightness: 5, speed: 3, direction: 0 },
  keymap: { base: [], fn: [] },
  macros: [],
  screen: null,
};

function mockProfiles(): MockProfile[] {
  try {
    const raw = localStorage.getItem(MOCK_PROFILES);
    return raw ? (JSON.parse(raw) as MockProfile[]) : [];
  } catch {
    return [];
  }
}

function saveMockProfiles(list: MockProfile[]) {
  try {
    localStorage.setItem(MOCK_PROFILES, JSON.stringify(list));
  } catch {
    /* browser preview only */
  }
}

const mockTrim = <T>(slots: (T | null)[]) => {
  const out = slots.slice();
  while (out.length && out[out.length - 1] === null) out.pop();
  return out;
};

async function mockLibrary(modelId: string): Promise<{ items: ScreenItem[]; shown: string | null }> {
  // Imported when used: screen.ts imports this module.
  const { getScreenState } = await import("./screen");
  const s = await getScreenState(modelId);
  return { items: s.items, shown: s.shown };
}

async function mockCurrent(modelId: string): Promise<MockCurrent> {
  const rec = (await lightingLoad()) ?? {};
  const saved = rec.savedPerKey as { colors?: Record<string, string>; brightness?: number } | null | undefined;
  const applied = rec.appliedEffect as EffectRequest | null | undefined;
  const lighting: MockLighting | null =
    saved && typeof saved === "object"
      ? { kind: "per-key", colors: { ...(saved.colors ?? {}) }, brightness: saved.brightness ?? 5 }
      : applied && typeof applied === "object"
        ? { kind: "effect", ...applied }
        : null;
  const lib = await mockLibrary(modelId);
  const shown = lib.items.find((i) => i.id === lib.shown);
  return {
    lighting,
    keymap: { base: mockKeymap.base.assignments, fn: mockKeymap.fn.assignments },
    macros: mockTrim(mockMacros.slots),
    screen: shown ? { id: shown.id, name: shown.name } : null,
  };
}

const sortedKeys = (l: KeyAssignment[]) => JSON.stringify([...l].sort((a, b) => a.led - b.led));

function mockSameLight(a: MockLighting, b: MockLighting | null): boolean {
  if (!b) return false;
  if (a.kind === "per-key" || b.kind === "per-key") {
    if (a.kind !== "per-key" || b.kind !== "per-key" || a.brightness !== b.brightness) return false;
    const ka = Object.keys(a.colors);
    return ka.length === Object.keys(b.colors).length && ka.every((k) => b.colors[k]?.toLowerCase() === a.colors[k]?.toLowerCase());
  }
  // As profiles.rs: the colour does not count while the rainbow is on.
  return (
    a.mode === b.mode &&
    a.rainbow === b.rainbow &&
    a.brightness === b.brightness &&
    a.speed === b.speed &&
    a.direction === b.direction &&
    (a.rainbow || a.color.toLowerCase() === b.color.toLowerCase())
  );
}

function mockMatches(p: MockProfile, part: ProfilePart, cur: MockCurrent): boolean {
  switch (part) {
    case "lighting":
      return !p.lighting || mockSameLight(p.lighting, cur.lighting);
    case "keymap":
      return !p.keymap || (sortedKeys(p.keymap.base) === sortedKeys(cur.keymap.base) && sortedKeys(p.keymap.fn) === sortedKeys(cur.keymap.fn));
    case "macros":
      return !p.macros || JSON.stringify(mockTrim(p.macros)) === JSON.stringify(cur.macros);
    case "screen":
      return !p.screen || cur.screen?.id === p.screen.id;
  }
}

const PARTS: ProfilePart[] = ["lighting", "keymap", "macros", "screen"];

function mockInfo(p: MockProfile, builtIn: boolean, cur: MockCurrent, items: ScreenItem[]): ProfileInfo {
  const has = (part: ProfilePart) => p[part] !== null;
  const item = p.screen ? items.find((i) => i.id === p.screen?.id) : undefined;
  return {
    id: p.id,
    name: builtIn ? "" : p.name,
    builtIn,
    createdMs: p.createdMs,
    updatedMs: p.updatedMs,
    lighting: !p.lighting
      ? null
      : p.lighting.kind === "effect"
        ? { kind: "effect", mode: p.lighting.mode, color: p.lighting.color, rainbow: p.lighting.rainbow, brightness: p.lighting.brightness }
        : { kind: "per-key", keys: Object.keys(p.lighting.colors).length, brightness: p.lighting.brightness },
    keymap: p.keymap ? p.keymap.base.length + p.keymap.fn.length : null,
    macros: p.macros ? p.macros.filter(Boolean).length : null,
    screen: p.screen ? { id: p.screen.id, name: item?.name ?? p.screen.name, inLibrary: !!item, pages: item?.pages ?? 0 } : null,
    onKeyboard: PARTS.some(has) && PARTS.every((part) => mockMatches(p, part, cur)),
    toWrite: PARTS.filter((part) => has(part) && !mockMatches(p, part, cur) && !(part === "screen" && !item)),
    otherModel: false,
  };
}

async function mockProfilesState(modelId: string): Promise<ProfilesState> {
  const cur = await mockCurrent(modelId);
  const { items } = await mockLibrary(modelId);
  const list = mockProfiles();
  return {
    profiles: list.map((p) => mockInfo(p, false, cur, items)),
    factory: mockInfo(MOCK_DEFAULT, true, cur, items),
    current: { lighting: !!cur.lighting, screen: cur.screen?.name ?? null },
    full: list.length >= 100,
  };
}

function mockNameTaken(list: MockProfile[], name: string, except?: string) {
  const n = name.trim().toLowerCase();
  return list.some((p) => p.id !== except && p.name.toLowerCase() === n);
}

function mockAdd(p: MockProfile): ProfileSaved {
  const list = mockProfiles();
  if (list.length >= 100) throw new Error("profile limit reached");
  let name = p.name.trim().slice(0, 40);
  for (let n = 2; mockNameTaken(list, name); n++) name = `${p.name.trim().slice(0, 34)} (${n})`;
  const id = `p${Date.now().toString(16)}${list.length}`;
  saveMockProfiles([...list, { ...p, id, name, createdMs: Date.now(), updatedMs: Date.now() }]);
  return { id, name };
}

async function mockCreateProfile(modelId: string, name: string, parts: ProfileParts): Promise<ProfileSaved> {
  await mockDelay(150);
  if (!name.trim()) throw new Error("profile name empty");
  if (mockNameTaken(mockProfiles(), name)) throw new Error("profile name taken");
  const cur = await mockCurrent(modelId);
  const p: MockProfile = {
    id: "",
    name,
    createdMs: 0,
    updatedMs: 0,
    lighting: parts.lighting ? cur.lighting : null,
    keymap: parts.keymap ? structuredClone(cur.keymap) : null,
    macros: parts.macros ? structuredClone(cur.macros) : null,
    screen: parts.screen ? cur.screen : null,
  };
  if (!PARTS.some((part) => p[part] !== null)) throw new Error("nothing to put in the profile");
  return mockAdd(p);
}

function mockChange(id: string, f: (list: MockProfile[], p: MockProfile) => void): Promise<void> {
  if (id === MOCK_DEFAULT.id) return Promise.reject(new Error("the default profile cannot be changed"));
  const list = mockProfiles();
  const p = list.find((x) => x.id === id);
  if (!p) return Promise.reject(new Error("unknown profile"));
  try {
    f(list, p);
  } catch (e) {
    return Promise.reject(e);
  }
  p.updatedMs = Date.now();
  saveMockProfiles(list);
  return mockDelay(120);
}

async function mockUpdateProfile(modelId: string, id: string): Promise<void> {
  const cur = await mockCurrent(modelId);
  return mockChange(id, (_, p) => {
    if (p.lighting && cur.lighting) p.lighting = cur.lighting;
    if (p.keymap) p.keymap = structuredClone(cur.keymap);
    if (p.macros) p.macros = structuredClone(cur.macros);
    if (p.screen && cur.screen) p.screen = cur.screen;
  });
}

async function mockImportProfile(bytes: ArrayBuffer): Promise<ProfileSaved> {
  await mockDelay(200);
  let f: Record<string, unknown>;
  try {
    f = JSON.parse(new TextDecoder().decode(bytes).replace(/^\s*/, "")) as Record<string, unknown>;
  } catch {
    throw new Error("not a profile file");
  }
  if (f?.kind === "kb-backup") throw new Error("a backup file, not a profile");
  if (f?.kind !== "keymotion-profile") throw new Error("not a profile file");
  if (typeof f.version !== "number") throw new Error("profile file damaged");
  if (f.version > 1) throw new Error("profile from a newer version");
  const p = f.profile as Partial<MockProfile> | undefined;
  if (!p || typeof p.name !== "string" || !p.name.trim()) throw new Error("profile file damaged");
  const profile: MockProfile = {
    id: "",
    name: p.name,
    createdMs: 0,
    updatedMs: 0,
    lighting: p.lighting ?? null,
    keymap: p.keymap ?? null,
    macros: p.macros ?? null,
    screen: p.screen ?? null,
  };
  if (!PARTS.some((part) => profile[part] !== null)) throw new Error("profile file damaged");
  return mockAdd(profile);
}

async function mockLoadProfilePart(modelId: string, id: string, part: ProfilePart): Promise<PartLoaded> {
  const p = id === MOCK_DEFAULT.id ? MOCK_DEFAULT : mockProfiles().find((x) => x.id === id);
  if (!p) throw new Error("unknown profile");
  if (part === "screen") throw new Error("the screen part is uploaded from the library");
  if (mockMatches(p, part, await mockCurrent(modelId))) return "same";
  await mockDelay(part === "lighting" ? 400 : 700);
  if (new URLSearchParams(location.search).get("failPart") === part) {
    throw new Error(`profile part failed (${part}): another program is using the keyboard (signalrgb)`);
  }
  if (part === "lighting" && p.lighting) {
    const rec = (await lightingLoad()) ?? {};
    if (p.lighting.kind === "effect") {
      const { mode, color, rainbow, brightness, speed, direction } = p.lighting;
      const effect = { mode, color, rainbow, brightness, speed, direction };
      await lightingSave({ ...rec, effect, appliedEffect: effect, savedPerKey: null, tab: "effects", draft: null });
    } else {
      const { colors, brightness } = p.lighting;
      await lightingSave({
        ...rec,
        perKey: colors,
        perKeyBrightness: brightness,
        savedPerKey: { colors, brightness },
        appliedEffect: null,
        tab: "per-key",
        draft: null,
      });
    }
  }
  if (part === "keymap" && p.keymap) {
    mockKeymap = {
      base: { assignments: p.keymap.base, writtenMs: Date.now(), fixed: [], builtin: [], pinned: [] },
      fn: { assignments: p.keymap.fn, writtenMs: Date.now(), fixed: [], builtin: [], pinned: [] },
      readMs: null,
      source: null,
    };
  }
  if (part === "macros" && p.macros) mockMacros = { ...mockMacros, slots: mockTrim(p.macros), writtenMs: Date.now() };
  return "written";
}

const mockDelay = (ms: number) => new Promise<void>((r) => setTimeout(r, ms));

/** A stand-in keyboard of AJAZZ's "AA" family: what it reports. */
export interface MockAa {
  modelId: string;
  /** The model file's name. */
  name: string;
  /** Its USB product string. */
  product: string;
  /** Its USB product id and release, as the reports write them. */
  pid: string;
  release: string;
  firmware: string;
  /** The product code in its device information (command 0x10). */
  productCode: number;
  /** The model file has a 2.4 GHz and a Bluetooth mode too. */
  wireless: boolean;
  /** The AK980 PRO's measured body: a knob, a side light, a screen tried
   *  on a keyboard. The V2 PRO's model file claims none of them. */
  ak980Body: boolean;
}

/** `?mock=aa769`: an AK980 PRO on AJAZZ's firmware 3.01 ("769");
 *  `?mock=aa8802`: an AK980 V2 PRO on firmware 1.29 (issue #221; its model
 *  file has the cable only). */
export const MOCK_AA = {
  aa769: {
    modelId: "ajazz-ak980-pro",
    name: "AJAZZ AK980 PRO",
    product: "AK980 PRO",
    pid: "8039",
    release: "0301",
    firmware: "3.01",
    productCode: 0x33,
    wireless: true,
    ak980Body: true,
  },
  aa8802: {
    modelId: "ajazz-ak980-v2-pro",
    name: "AJAZZ AK980 V2 PRO",
    product: "AJAZZ AK980 V2 PRO",
    pid: "8802",
    release: "0129",
    firmware: "1.29",
    productCode: 14,
    wireless: false,
    ak980Body: false,
  },
} satisfies Record<string, MockAa>;

/** Browser preview only: the stand-in "AA" keyboard the address asks for
 *  (`?mock=aa769`, `?mock=aa8802`), if any. */
export function mockAa(): MockAa | null {
  if (!import.meta.env.DEV || inTauri || typeof location === "undefined") return null;
  const mode = new URLSearchParams(location.search).get("mock") ?? "";
  return Object.hasOwn(MOCK_AA, mode) ? MOCK_AA[mode as keyof typeof MOCK_AA] : null;
}

/** The backup the stand-in "AA" keyboard's first connection left. */
export function mockAaBackupFile(aa: MockAa, atMs = 1763500000000): string {
  return `aa-${aa.pid}-${aa.release}-${atMs}.json`;
}

/** `?mock=aa769`, `aa8802`: when a save of each kind last read back on the
 *  stand-in keyboard (`AaStatus.readBack`), and who follows its list. */
const mockReadBack: AaReadBack = { effect: null, perKey: null, keymap: null, macros: null, restore: null };
const mockKeyboardListeners = new Set<(k: KeyboardInfo[]) => void>();

/** Browser preview only: a save of `kind` went well on the stand-in
 *  keyboard; the pages get its list again, as from the backend after a
 *  save that read back. */
export function mockSaved(kind: keyof AaReadBack) {
  if (!import.meta.env.DEV || inTauri) return;
  mockReadBack[kind] = Date.now();
  const list = mockKeyboards();
  mockKeyboardListeners.forEach((cb) => cb(list));
}

/** Browser-only stand-in mirroring what the hardware reported on 2026-11-10. */
function mockKeyboards(): KeyboardInfo[] {
  const mode = new URLSearchParams(location.search).get("mock") ?? "bluetooth";
  if (mode === "none" || mode in MOCK_AK980) return [];
  const aa = mockAa();
  if (aa) return [mockAaKeyboard(aa)];
  const usb = mode === "usb";
  const dongle = mode === "dongle";
  const usbFeatures: KeyboardInfo["features"] = ["lighting", "per-key-rgb", "keymap", "macros", "screen", "clock"];
  return [
    {
      key: `ajazz-ak980-pro:${usb ? "Usb" : dongle ? "Dongle" : "Bluetooth"}`,
      modelId: "ajazz-ak980-pro",
      protocol: "sonix-ff13",
      recordId: "ajazz-ak980-pro",
      limits: FF13_LIMITS,
      batteryOverUsb: false,
      modelName: "AJAZZ AK980 PRO",
      vendor: "AJAZZ",
      layout: "98",
      keyCount: 97,
      hasKnob: true,
      hasSideLight: true,
      screen: { width: 240, height: 135, verified: true },
      connection: usb ? "usb" : dongle ? "dongle" : "bluetooth",
      product: usb ? "AK980 PRO" : null,
      firmware: usb ? mockFirmware() : null,
      // What the app drives in each mode (kb_core::app_capabilities).
      features: usb ? usbFeatures : dongle ? [] : ["battery"],
      modes: [
        { connection: "usb", features: usbFeatures, verified: true },
        { connection: "dongle", features: [], verified: false },
        { connection: "bluetooth", features: ["battery"], verified: true },
      ],
      hasCommandChannel: usb || dongle,
      hasDisplayChannel: usb,
      bleName: usb || dongle ? null : "AK980 PRO-1",
      bleAddress: usb || dongle ? null : "AA:BB:CC:DD:EE:FF",
      bleConnected: !usb && !dongle,
      battery: usb || dongle ? null : { percent: 94, readAtMs: Date.now() - 40_000 },
      geometry: ak980Geometry as GeometryInfo,
    },
  ];
}

/** The limits of a keyboard of AJAZZ's "AA" family (driver.rs
 *  `family::limits`): 140 frames (its own report says 146; never above the
 *  app's), none proven, no "Disabled", "While held" or double click. */
const AA_LIMITS: KeyboardInfo["limits"] = {
  brightness: { min: 0, max: 5 },
  speed: { min: 0, max: 5 },
  macroBudget: "aa512",
  screen: { maxFrames: 140, provenFrames: 0, pageMs: 145 },
  keyActions: { disabled: false, holdMacro: false, doubleClick: false },
};

/**
 * `?mock=aa769`: an AK980 PRO on AJAZZ's firmware 3.01 ("769") on the cable,
 * the "AA" family, as the simulator reports it; `?mock=aa8802`: an AK980 V2
 * PRO on firmware 1.29, the same family. `&aa=` adds states, comma
 * separated: `insane`, `notread`, `nobackup` (why nothing is written);
 * `blocked` (live lights don't show on its keys for now: it was just
 * switched on or reset); `other` (another program talks to it); `charging`; `clock` (its clock page is at
 * risk: lib/screen.ts and live.ts); `nocolor` (a backup that doesn't know
 * its colour: lib/aa.ts); `cut` (the quiet time after a stopped upload:
 * lib/screen.ts); `elsewhere` (a key and a macro set in AJAZZ's tool, the
 * factory reset on Fn+Space); `stale` (saves see keys and macros changed
 * in another program).
 */
function mockAaKeyboard(aa: MockAa): KeyboardInfo {
  const flags = new Set((new URLSearchParams(location.search).get("aa") ?? "").split(",").filter(Boolean));
  const features: KeyboardInfo["features"] = ["lighting", "per-key-rgb", "keymap", "macros", "screen", "clock", "battery"];
  const readOnly: AaStatus["readOnly"] = flags.has("insane")
    ? { kind: "not-sane", reasons: ["keymap page 0x0E at slot 12 is not one this app knows"], readFailed: false }
    : flags.has("notread")
      ? { kind: "not-sane", reasons: ["no answer to command 0x10"], readFailed: true }
      : flags.has("nobackup")
        ? { kind: "no-backup", error: "Access is denied. (os error 5)" }
        : null;
  const liveLightsOff: AaStatus["liveLightsOff"] = flags.has("blocked")
    ? { kind: "blocked", reason: "the keyboard was just switched on or reset and ignores live lights for a moment" }
    : null;
  const wireless: KeyboardInfo["modes"] = aa.wireless
    ? [
        { connection: "dongle", features: [], verified: false },
        { connection: "bluetooth", features: ["battery"], verified: true },
      ]
    : [];
  return {
    key: `${aa.modelId}.aa:Usb`,
    modelId: aa.modelId,
    protocol: "ajazz-aa",
    recordId: `${aa.modelId}.aa`,
    limits: AA_LIMITS,
    batteryOverUsb: true,
    device: {
      battery: 100,
      charge: flags.has("charging") ? "charging" : null,
      screenMaxFrames: 146,
    },
    aaStatus: {
      readOnly,
      liveLightsOff,
      otherProgramSuspected: flags.has("other"),
      backup: readOnly?.kind === "no-backup" ? null : mockAaBackupFile(aa),
      effectColorKnown: true,
      readBack: { ...mockReadBack },
    },
    modelName: aa.name,
    vendor: "AJAZZ",
    layout: "98",
    keyCount: 97,
    hasKnob: aa.ak980Body,
    hasSideLight: aa.ak980Body,
    screen: { width: 240, height: 135, verified: aa.ak980Body },
    connection: "usb",
    product: aa.product,
    firmware: aa.firmware,
    features,
    modes: [{ connection: "usb", features, verified: false }, ...wireless],
    hasCommandChannel: true,
    hasDisplayChannel: true,
    bleName: null,
    bleAddress: null,
    bleConnected: false,
    battery: { percent: 100, readAtMs: Date.now() - 20_000 },
    geometry: (aa.ak980Body ? ak980Geometry : v2ProGeometry) as GeometryInfo,
  };
}

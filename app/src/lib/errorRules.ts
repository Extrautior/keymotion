// Which message a backend error gets (lib/errors.ts shows it): the
// backend's error text is technical and English, and each rule below picks
// the translated message that says what happened and what to do, with the
// numbers the message takes from the original text.
//
// No imports: tools/aa-ui.test.mjs runs this file in Node.

import type { MessageKey, MessageVars } from "./i18n";

/** A pattern, its message, and the numbers the message takes from the
 *  original text. */
type Rule = [RegExp, MessageKey, ((raw: string) => MessageVars | undefined)?];

/** "screen upload cancelled after 399 of 586 parts": how far it got. */
export function uploadCancelledAt(raw: string): { done: number; total: number } | null {
  const m = /screen upload cancelled after (\d+) of (\d+) parts/i.exec(raw);
  return m ? { done: Number(m[1]), total: Number(m[2]) } : null;
}

/** "a screen upload stopped part-way; no commands for another 4200 ms":
 *  the wait in whole seconds, at least 1. */
export function uploadWaitSeconds(raw: string): number | null {
  const m = /no commands for another (\d+) ms/i.exec(raw);
  return m ? Math.max(1, Math.ceil(Number(m[1]) / 1000)) : null;
}

/** "3 macros with 200 steps take 812 bytes; the keyboard takes 512": the
 *  bytes needed and the keyboard's memory. */
export function macroBytes(raw: string): { bytes: number; limit: number } | null {
  const m = /take (\d+) bytes; the keyboard takes (\d+)/i.exec(raw);
  return m ? { bytes: Number(m[1]), limit: Number(m[2]) } : null;
}

const RULES: Rule[] = [
  // A keyboard of AJAZZ's "AA" family (aa.rs, kb_core::aa): first, since
  // their texts carry the driver's own errors after a colon.
  [/the restore stopped while writing/i, "err.aa.restoreStopped"],
  [/the keyboard on the usb cable could not be read/i, "err.aa.notRead"],
  [/did not answer when it was opened; it is tried again later/i, "err.aa.reopenLater"],
  [/could not be backed up first, so nothing was restored/i, "err.aa.restoreNoBackup"],
  [/backup is not of the keyboard on the usb cable|backup is from another keyboard/i, "err.aa.otherKeyboard"],
  [/not a keyboard backup|backup not read|backup format \d+ is not known|backup damaged:/i, "err.aa.badBackup"],
  [/does not look as expected, so nothing is written/i, "err.aa.notSane"],
  [/no backup of the keyboard could be saved/i, "err.aa.noBackup"],
  [/does not report its effect colou?r/i, "err.aa.color"],
  [/screen upload cancelled after \d+ of \d+ parts/i, "err.aa.cancelled", (raw) => uploadCancelledAt(raw) ?? undefined],
  [/screen upload cancelled before it started/i, "err.aa.cancelledBefore"],
  [/screen upload stopped part-way; no commands for another/i, "err.aa.wait", (raw) => ({ seconds: uploadWaitSeconds(raw) ?? 5 })],
  // Why live lights are held back for a moment (aa.rs `LIVE_SETTLING`).
  [/just switched on or reset and ignores live lights/i, "err.aa.settling"],
  [/cannot repeat while the key is held/i, "err.aa.holdMacro"],
  [/macros with \d+ steps take \d+ bytes; the keyboard takes/i, "err.aa.macroMemory", (raw) => macroBytes(raw) ?? undefined],
  [/not supported on this keyboard/i, "err.aa.unsupported"],
  // A save made against keys or macros changed in another program meanwhile
  // (aa.rs `ERR_KEYS_CHANGED`, `ERR_MACROS_CHANGED`), one that would replace
  // a macro made there, and a per-app profile whose macros would.
  [/keys changed in another program since keymotion read them/i, "err.aa.keysChanged"],
  [/macros changed in another program since keymotion read them/i, "err.aa.macrosChanged"],
  [
    /macro \d+ on the keyboard was made in another program and is not replaced/i,
    "err.aa.macroElsewhere",
    (raw) => {
      const m = /macro (\d+) on the keyboard/i.exec(raw);
      return m ? { slot: Number(m[1]) } : undefined;
    },
  ],
  [/the profile's macros were not loaded: they would replace a macro made in another program/i, "err.aa.profileMacros"],
  // The app stopped waiting (DeviceHandle::call): the keyboard is busy, a
  // screen upload most likely, and the request still waits its turn.
  [/keyboard did not answer in time/i, "err.busy"],
  [/would replace the keyboard's clock page; not acknowledged/i, "err.clockPage"],
  [/not with the keyboard simulator/i, "err.sim.start"],
  // Writes refused before anything was sent (device.rs `WriteBlock`).
  [/more than one keyboard on the usb cable/i, "err.several"],
  // Key writes over 2.4 GHz (device.rs `apply_keymap_wireless`): a first save
  // without a record needs the cable; a whole-layer or per-key upload may
  // stop between pages; the keyboard behind the receiver may not answer.
  [/connect the usb cable once: over 2\.4 ghz/i, "err.kmNeedsCableOnce"],
  [/keymap upload interrupted|per-key upload interrupted/i, "err.keymapPartial"],
  [/did not answer through the 2\.4 ghz receiver/i, "err.receiverNoAnswer"],
  [/keyboard settings over the usb cable are not verified yet/i, "err.settingsCable"],
  [/macro upload interrupted/i, "err.macroInterrupted"],
  [/another program is using the keyboard \(ajazz-driver\)/i, "err.conflict.ajazz"],
  [/another program is using the keyboard \(signalrgb\)/i, "err.conflict.signalrgb"],
  [/another program is using the keyboard \(openrgb\)/i, "err.conflict.openrgb"],
  [/another program is using the keyboard \(kb-cli\)/i, "err.conflict.kb"],
  [/untested keyboard firmware/i, "err.untested"],
  [/write cancelled by the user/i, "err.cancelled"],
  // Profiles and profile files (profiles.rs). A load's own failure reads
  // "profile part failed (keymap): …" and falls through to its cause.
  [/a backup file, not a profile/i, "err.profile.backup"],
  [/not a profile file/i, "err.profile.notProfile"],
  [/profile from a newer version/i, "err.profile.newer"],
  [/profile file damaged/i, "err.profile.damaged"],
  [/profile file too large/i, "err.profile.tooLarge"],
  [/profile for another keyboard model/i, "err.profile.otherModel"],
  [/profile name taken/i, "err.profile.nameTaken"],
  [/profile name empty/i, "err.profile.name"],
  [/profile limit reached/i, "err.profile.full"],
  [/nothing to put in the profile/i, "err.profile.nothing"],
  [/blocked by (the )?safety guard/i, "err.guard"],
  [/screen upload stopped/i, "err.uploadStopped"],
  [/live mode is off/i, "err.liveOff"],
  [/fn key cannot be reassigned/i, "err.fn"],
  [/unsupported keyboard firmware/i, "err.firmware"],
  [/factory backup cannot be removed/i, "err.factory"],
  [/no official driver copy/i, "err.noDriver"],
  [/factory animation; not acknowledged/i, "err.factoryAck"],
  [/larger than|too large|at most 4096|frames; the keyboard takes|more than \d+ frames/i, "err.tooLarge"],
  [/not a gif|not a readable gif|no frames|expected binary data|unsupported/i, "err.badFile"],
  // "AA": "the effect read back differs from what was written".
  [/echoed different data|checksum|read back differs from what was written/i, "err.verify"],
  // "AA": "no answer to command 0x13", "only 32 of 64 bytes were written".
  [/refused|no valid echo|stayed busy|timed? ?out|status 0x|no answer to command|bytes were written/i, "err.noAnswer"],
  // "AA": "channel not usable: …" (the keyboard went away).
  [
    /no keyboard|not connected|no command channel|disconnected|unavailable|no device|not found|access denied|channel not usable/i,
    "err.noKeyboard",
  ],
  [/not saved|os error|permission/i, "err.save"],
];

/** Situations the user can fix (another program open, no cable, a name
 *  taken, a wrong file): the log records them as warnings ("action
 *  refused"), so real errors stand out in the diagnostics. */
export const EXPECTED: ReadonlySet<MessageKey> = new Set<MessageKey>([
  "err.aa.reopenLater",
  "err.aa.otherKeyboard",
  "err.aa.notSane",
  "err.aa.settling",
  "err.aa.noBackup",
  "err.aa.color",
  "err.aa.cancelled",
  "err.aa.cancelledBefore",
  "err.aa.wait",
  "err.aa.holdMacro",
  "err.aa.macroMemory",
  "err.aa.unsupported",
  "err.aa.keysChanged",
  "err.aa.macrosChanged",
  "err.aa.macroElsewhere",
  "err.aa.profileMacros",
  "err.busy",
  "err.clockPage",
  "err.sim.start",
  "err.several",
  "err.kmNeedsCableOnce",
  "err.keymapPartial",
  "err.receiverNoAnswer",
  "err.settingsCable",
  "err.macroInterrupted",
  "err.conflict.ajazz",
  "err.conflict.signalrgb",
  "err.conflict.openrgb",
  "err.conflict.kb",
  "err.untested",
  "err.cancelled",
  "err.profile.backup",
  "err.profile.notProfile",
  "err.profile.newer",
  "err.profile.damaged",
  "err.profile.tooLarge",
  "err.profile.otherModel",
  "err.profile.nameTaken",
  "err.profile.name",
  "err.profile.full",
  "err.profile.nothing",
  "err.liveOff",
  "err.fn",
  "err.factory",
  "err.noDriver",
  "err.factoryAck",
  "err.tooLarge",
  "err.badFile",
  "err.noKeyboard",
]);

/** The message for a backend error text, and its numbers. */
export function errorRule(raw: string): { key: MessageKey; vars?: MessageVars } {
  const hit = RULES.find(([re]) => re.test(raw));
  if (!hit) return { key: "err.generic" };
  const vars = hit[2]?.(raw);
  return vars ? { key: hit[1], vars } : { key: hit[1] };
}

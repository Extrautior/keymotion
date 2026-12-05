// AJAZZ's newer AK980 PRO firmwares move the keyboard to another command
// set (the "AA" family). Keymotion drives firmware 769 (3.01) in beta: the
// model file has its USB modes, 0C45:8039 and the "AA" layout on 0C45:8009,
// so such a keyboard is a normal one and never reaches this file. What does
// is an AK980 PRO the backend doesn't take: one on an AJAZZ firmware
// Keymotion doesn't know yet (AJAZZ's own tools also find the keyboard
// under 0x8029, and one calling itself "AK980 PRO" under 0x8802; the AK980
// V2 PRO there is a model of its own), which gets nothing sent to it and a
// card of its own (Welcome, the pane on the left, the tray) with "Request
// support".
//
// What tells the new firmwares apart from the old one is their screen
// channel, a collection with usage page 0xFF67, which the old firmware
// never has; 0C45:8039 is always one of them. The collections and the USB
// release number come from the keyboard's support details (read from
// Windows; nothing is sent to the keyboard).
//
// A 2.4 GHz receiver Keymotion doesn't take (another maker's, or an AJAZZ
// one that doesn't name the keyboard) is never one of them: its card asks
// for the keyboard on the cable instead (`looksLikeReceiver`).
//
// No imports: tools/new-firmware.test.mjs runs this file in Node.

/** What a keyboard's support details say (lib/ipc.ts `unsupportedReport`). */
export interface KeyboardDetails {
  /** The USB release number (BCD), 0x0301 for 3.01. */
  release: number | null;
  /** The usage page of each collection. */
  pages: number[];
}

/** The new firmware's screen channel. */
export const NEW_FIRMWARE_PAGE = 0xff67;

/** The release number and usage pages from the support details' text
 *  ("USB ids: VID 0C45, PID 8009, release 0x0301", "usage page 0xFF67"). */
export function parseDetails(text: string): KeyboardDetails {
  const release = /release 0x([0-9A-F]{4})/i.exec(text);
  const pages = Array.from(text.matchAll(/usage page 0x([0-9A-F]{4})/gi), (m) => parseInt(m[1]!, 16));
  return { release: release ? parseInt(release[1]!, 16) : null, pages };
}

const ids = (id: string) => id.toUpperCase().split(":");

/** The 2.4 GHz receivers' product ids under SONiX's vendor id (AJAZZ's own
 *  and other makers'), 0xFEF9 to 0xFEFE. */
export const RECEIVER_PIDS = { first: 0xfef9, last: 0xfefe } as const;

/** Words in a receiver's name, matched in lower case without spaces
 *  ("2.4 GHz" too). */
const RECEIVER_WORDS = ["dongle", "2.4g", "receiver"];

/** An unknown device that looks like a 2.4 GHz receiver, not a keyboard:
 *  one of SONiX's receiver ids, or "Dongle", "2.4G" or "Receiver" in its
 *  name. Keymotion works with the keyboard on its cable. The support
 *  request notes it too (app/src-tauri/src/diagnostics.rs
 *  `looks_like_receiver`, the same rule). A device on Bluetooth (the id's
 *  bus, "0C45:FEFC:bluetooth") never is: receivers sit on USB. */
export function looksLikeReceiver(k: { id: string; name: string | null }): boolean {
  const [vid, pid, bus] = ids(k.id);
  if (bus === "BLUETOOTH") return false;
  const n = parseInt(pid ?? "", 16);
  if (vid === "0C45" && n >= RECEIVER_PIDS.first && n <= RECEIVER_PIDS.last) return true;
  const name = (k.name ?? "").toLowerCase().replace(/\s+/g, "");
  return RECEIVER_WORDS.some((w) => name.includes(w));
}

/** A SONiX-made keyboard that calls itself AK980 PRO: its details tell
 *  whether it runs the new firmware. A receiver never is. */
export function isAk980Candidate(k: { id: string; name: string | null }): boolean {
  return ids(k.id)[0] === "0C45" && /AK980\s*PRO/i.test(k.name ?? "") && !looksLikeReceiver(k);
}

/** An unknown keyboard is an AK980 PRO on one of AJAZZ's new firmwares:
 *  0C45:8039 always (one the backend didn't take), any other id when its
 *  collections include usage page 0xFF67. */
export function isNewAk980Firmware(k: { id: string; name: string | null }, details?: KeyboardDetails | null): boolean {
  if (!isAk980Candidate(k)) return false;
  if (ids(k.id)[1] === "8039") return true;
  return !!details?.pages.includes(NEW_FIRMWARE_PAGE);
}

/** "3.01" from the release number 0x0301 (binary-coded decimal). */
export function firmwareVersion(release: number | null | undefined): string | null {
  if (release == null) return null;
  return `${(release >> 8).toString(16)}.${(release & 0xff).toString(16).padStart(2, "0")}`;
}

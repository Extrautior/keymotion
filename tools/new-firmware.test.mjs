// node --test tools/new-firmware.test.mjs
// How the page tells an AK980 PRO on one of AJAZZ's new firmwares from one
// on the old firmware among the keyboards the backend doesn't take
// (app/src/lib/newFirmware.ts; Node runs the TypeScript file as it is).
// Firmware 769 (3.01) is supported in beta, so such a keyboard is not in
// that list; what is: an AK980 PRO on a firmware Keymotion doesn't know yet.
// And which of them look like a 2.4 GHz receiver (their card asks for the
// keyboard on the cable).
import assert from "node:assert/strict";
import { test } from "node:test";
import {
  firmwareVersion,
  isAk980Candidate,
  isNewAk980Firmware,
  looksLikeReceiver,
  parseDetails,
} from "../app/src/lib/newFirmware.ts";

const details = (pid, release, pages) =>
  [
    "Keymotion keyboard support request",
    "Keyboard: AK980 PRO",
    "Maker: SONiX",
    `USB ids: VID 0C45, PID ${pid}, release 0x${release}`,
    "Connection: USB",
    "",
    `Collections (${pages.length}):`,
    ...pages.map((p, i) => `  ${i + 1}. usage page 0x${p}, usage 0x0001, interface ${i}`),
  ].join("\n");

test("0C45:8039 the backend didn't take is a new firmware, whatever its details say", () => {
  const k = { id: "0C45:8039:usb", name: "AK980 PRO" };
  assert.equal(isNewAk980Firmware(k), true);
  assert.equal(isNewAk980Firmware(k, parseDetails(details("8039", "0301", ["0001"]))), true);
});

test("0C45:8029 and 0C45:8802 with a usage page 0xFF67 collection are a new firmware", () => {
  const d = parseDetails(details("8029", "0302", ["0001", "000C", "FF67", "FF68"]));
  assert.deepEqual(d, { release: 0x0302, pages: [0x0001, 0x000c, 0xff67, 0xff68] });
  assert.equal(firmwareVersion(d.release), "3.02");
  for (const pid of ["8029", "8802"]) {
    assert.equal(isNewAk980Firmware({ id: `0C45:${pid}:usb`, name: "AK980 PRO" }, d), true, pid);
  }
});

test("0C45:8009 with a usage page 0xFF67 collection is the new firmware", () => {
  const k = { id: "0C45:8009:usb", name: "AK980 PRO" };
  const d = parseDetails(details("8009", "0301", ["0001", "000C", "FF67"]));
  assert.deepEqual(d, { release: 0x0301, pages: [0x0001, 0x000c, 0xff67] });
  assert.equal(isNewAk980Firmware(k, d), true);
  assert.equal(firmwareVersion(d.release), "3.01");
  for (const pid of ["8029", "8802"]) {
    assert.equal(isNewAk980Firmware({ id: `0C45:${pid}:usb`, name: "AK980 PRO" }, d), true, pid);
  }
});

test("0C45:8009 on the old firmware (0xFF13, no 0xFF67) is not", () => {
  const k = { id: "0C45:8009:usb", name: "AK980 PRO" };
  assert.equal(isNewAk980Firmware(k, parseDetails(details("8009", "0106", ["0001", "000C", "FF13"]))), false);
  // Until its details are read, it isn't either.
  assert.equal(isNewAk980Firmware(k), false);
  assert.equal(isNewAk980Firmware(k, null), false);
});

test("other makers and other names are never it", () => {
  const d = parseDetails(details("8009", "0301", ["FF67"]));
  assert.equal(isNewAk980Firmware({ id: "3554:8039:usb", name: "AK980 PRO" }, d), false);
  assert.equal(isNewAk980Firmware({ id: "0C45:8039:usb", name: "AK820 PRO" }, d), false);
  assert.equal(isNewAk980Firmware({ id: "0C45:8039:usb", name: null }, d), false);
  assert.equal(isAk980Candidate({ id: "0c45:8009:usb", name: "ajazz ak980pro" }), true);
});

test("versions read as AJAZZ writes them", () => {
  assert.equal(firmwareVersion(0x0301), "3.01");
  assert.equal(firmwareVersion(0x0106), "1.06");
  assert.equal(firmwareVersion(0x0310), "3.10");
  assert.equal(firmwareVersion(null), null);
  assert.equal(parseDetails("no ids here").release, null);
});

test("a 2.4 GHz receiver: SONiX's receiver ids, or what its name says", () => {
  // 0C45:FEF9 to 0C45:FEFE, whatever the name (AJAZZ's and other makers'
  // receivers; AJAZZ's own one names the AK980 PRO and is driven).
  for (const pid of ["FEF9", "FEFA", "FEFC", "FEFE", "fefb"]) {
    assert.equal(looksLikeReceiver({ id: `0C45:${pid}:usb`, name: "Keyboard" }), true, pid);
    assert.equal(looksLikeReceiver({ id: `0C45:${pid}:usb`, name: null }), true, pid);
  }
  // "Dongle", "2.4G" or "Receiver" in the name, any case and spacing, any maker.
  for (const name of ["HS USB Dongle", "AULA 2.4G Wireless", "2.4 GHz Keyboard", "USB RECEIVER", "AK980 PRO 2.4g"]) {
    assert.equal(looksLikeReceiver({ id: "258A:0049:usb", name }), true, name);
  }
  // Keyboards, and ids beside the receivers'.
  for (const k of [
    { id: "0C45:8009:usb", name: "SONiX AK820 PRO" },
    { id: "0C45:8039:usb", name: "AK980 PRO" },
    { id: "0C45:FEF8:usb", name: "AK980 PRO" },
    { id: "0C45:FEFF:usb", name: null },
    { id: "258A:FEFE:usb", name: "Gaming Keyboard" },
    { id: "0C45:8802:usb", name: "AJAZZ AK980 V2 PRO" },
    // Never a device on Bluetooth: receivers sit on USB.
    { id: "0C45:FEFC:bluetooth", name: "HS USB Dongle" },
    { id: "0C45:FEFE:bluetooth", name: null },
  ]) {
    assert.equal(looksLikeReceiver(k), false, k.id);
  }
});

test("a receiver that calls itself AK980 PRO is not a new firmware: its card asks for the cable", () => {
  const d = parseDetails(details("FEFA", "0100", ["0001", "FF67", "FF68"]));
  for (const k of [
    { id: "0C45:FEFA:usb", name: "AK980 PRO" },
    { id: "0C45:8029:usb", name: "AJAZZ AK980 PRO 2.4G" },
  ]) {
    assert.equal(isAk980Candidate(k), false, k.id);
    assert.equal(isNewAk980Firmware(k, d), false, k.id);
  }
  // The keyboard on the cable still is.
  assert.equal(isNewAk980Firmware({ id: "0C45:8029:usb", name: "AK980 PRO" }, d), true);
});

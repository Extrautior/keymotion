// What the app shows while no keyboard is connected: the models it supports,
// where the list of keyboards lives, and a stand-in keyboard for the pages
// that work without one (tools and the screen library).

import type { GeometryInfo } from "../bindings/GeometryInfo";
import type { KeyboardInfo } from "../bindings/KeyboardInfo";
import type { KeyboardLimits } from "../bindings/KeyboardLimits";
import type { Locale } from "./i18n/locales";
// Generated from Rust by `cargo test` (dto.rs export_mock_geometry).
import ak980Geometry from "../bindings/geometry-ajazz-ak980-pro.json";

/** The keyboard the app supports today (site: help/keyboards), the one the
 *  stand-in below is and whose new firmware has a card of its own. */
export const SUPPORTED_MODEL = "AJAZZ AK980 PRO";
export const SUPPORTED_MODEL_ID = "ajazz-ak980-pro";

/** Every keyboard the Welcome page names (site: help/keyboards); `beta`:
 *  support for it is new and still being tested. */
export const SUPPORTED_MODELS: readonly { id: string; name: string; beta: boolean }[] = [
  { id: SUPPORTED_MODEL_ID, name: SUPPORTED_MODEL, beta: false },
  { id: "ajazz-ak980-v2-pro", name: "AJAZZ AK980 V2 PRO", beta: true },
];

/** The project's documentation site (site/, published from main). */
export const DOCS_URL = "https://cebersaban44-rgb.github.io/keymotion/";

/** Each interface language's folder on the documentation site (English is the root). */
const DOCS_FOLDER: Record<Locale, string> = { en: "", tr: "tr/", ru: "ru/", "zh-CN": "zh-cn/" };

/** A page of the documentation site in the interface language ("" is the home page). */
export const docsPage = (path: string, locale: Locale) => `${DOCS_URL}${DOCS_FOLDER[locale]}${path}`;

/**
 * The limits of a keyboard of SONiX's "04 xx" family (the backend's
 * driver.rs `family::limits`): the stand-in keyboard's, and the browser
 * preview's.
 */
export const FF13_LIMITS: KeyboardLimits = {
  brightness: { min: 0, max: 5 },
  speed: { min: 0, max: 5 },
  macroBudget: "ff13",
  screen: { maxFrames: 140, provenFrames: 135, pageMs: 145 },
  keyActions: { disabled: true, holdMacro: true, doubleClick: true },
};

/**
 * Stand-in for the supported model while nothing is connected. No channel
 * is open and no feature is usable, so every page that gets it shows its
 * "connect the cable" state and sends nothing; the drawing and the screen
 * library (stored per model) still work.
 */
export const OFFLINE_KEYBOARD: KeyboardInfo = {
  key: "offline",
  modelId: SUPPORTED_MODEL_ID,
  protocol: "sonix-ff13",
  recordId: SUPPORTED_MODEL_ID,
  limits: FF13_LIMITS,
  batteryOverUsb: false,
  modelName: SUPPORTED_MODEL,
  vendor: "AJAZZ",
  layout: "98",
  keyCount: 97,
  hasKnob: true,
  hasSideLight: true,
  screen: { width: 240, height: 135, verified: true },
  connection: "usb",
  product: null,
  firmware: null,
  features: [],
  modes: [],
  hasCommandChannel: false,
  hasDisplayChannel: false,
  bleName: null,
  bleAddress: null,
  bleConnected: false,
  battery: null,
  geometry: ak980Geometry as GeometryInfo,
};

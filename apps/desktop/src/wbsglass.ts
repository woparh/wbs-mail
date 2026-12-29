// WBSGlass — режим стекла для WBS Mail, портирован из WBS Kit (`src/shared/wbsglass.js`).
// По мотивам раздела «Стекло и прозрачность» RustyFiles 1.3.5. Дефолты и формулы те же, что в Kit:
// стекло меняется только при body[data-wbsglass="on"], по умолчанию режим выключен.
// Палитра (--accent-rgb / --accent2-rgb) и шрифт ANS остаются родными для WBS Mail.

import type { WbsGlassPrefs } from "./types";

export const WBSGLASS_DEFAULTS: Readonly<WbsGlassPrefs> = Object.freeze({
  on: false,
  frost: 52,
  tint: 50,
  refract: 67,
  sat: 50,
  surface: 62,
  flat: false,
  freeze: false,
});

export const WBSGLASS_SLIDERS = ["frost", "tint", "refract", "sat", "surface"] as const;
export type WbsGlassSlider = (typeof WBSGLASS_SLIDERS)[number];
export type WbsGlassBool = "on" | "flat" | "freeze";

const BOOL_KEYS: readonly WbsGlassBool[] = ["on", "flat", "freeze"];

function toUnit(value: unknown, fallback: number): number {
  // `null`, `""`, booleans and objects are not valid slider values (Number(null) would be 0).
  if (typeof value !== "number" && typeof value !== "string") return fallback;
  if (typeof value === "string" && value.trim() === "") return fallback;
  const n = Number(value);
  if (!Number.isFinite(n)) return fallback;
  return Math.max(0, Math.min(100, Math.round(n)));
}

/** Brings any stored value to the full seven-parameter + switch shape with WBS Kit defaults. */
export function normalizeWbsGlass(raw: unknown): WbsGlassPrefs {
  const h = raw && typeof raw === "object" ? (raw as Record<string, unknown>) : {};
  const out = {} as WbsGlassPrefs;
  for (const key of WBSGLASS_SLIDERS) out[key] = toUnit(h[key], WBSGLASS_DEFAULTS[key]);
  for (const key of BOOL_KEYS) {
    out[key] = typeof h[key] === "boolean" ? (h[key] as boolean) : WBSGLASS_DEFAULTS[key];
  }
  return out;
}

/** How many of the seven glass parameters differ from the defaults (the on switch is ignored). */
export function wbsGlassChanged(raw: unknown): number {
  const wg = normalizeWbsGlass(raw);
  let changed = 0;
  for (const key of WBSGLASS_SLIDERS) {
    if (wg[key] !== WBSGLASS_DEFAULTS[key]) changed += 1;
  }
  if (wg.flat !== WBSGLASS_DEFAULTS.flat) changed += 1;
  if (wg.freeze !== WBSGLASS_DEFAULTS.freeze) changed += 1;
  return changed;
}

let freezeBound = false;

function updateFrozen(): void {
  const body = document.body;
  if (!body) return;
  const frozen = body.dataset.wbsgFreeze === "1" && (document.hidden || !document.hasFocus());
  body.dataset.wbsgFrozen = frozen ? "1" : "0";
}

function bindFreeze(): void {
  if (freezeBound) return;
  freezeBound = true;
  window.addEventListener("blur", updateFrozen);
  window.addEventListener("focus", updateFrozen);
  document.addEventListener("visibilitychange", updateFrozen);
}

/**
 * Applies WBSGlass to body: data attributes for CSS and --wbsg-* custom properties for the
 * formulas. Called on startup/after hydration and for live slider previews.
 */
export function applyWbsGlass(raw: unknown): WbsGlassPrefs {
  const wg = normalizeWbsGlass(raw);
  // Android has no WBSGlass controls (and no backdrop blur): a pref synced from Windows
  // must never switch the phone to the translucent desktop glass mode.
  if (document.documentElement.dataset.platform === "android") wg.on = false;
  const body = document.body;
  if (!body) return wg;
  body.dataset.wbsglass = wg.on ? "on" : "off";
  body.dataset.wbsgFlat = wg.flat ? "1" : "0";
  body.dataset.wbsgFreeze = wg.freeze ? "1" : "0";
  for (const key of WBSGLASS_SLIDERS) {
    body.style.setProperty(`--wbsg-${key}`, String(wg[key]));
  }
  bindFreeze();
  updateFrozen();
  return wg;
}

/** Window maximized state from the native side, used by «Отключать преломление…». */
export function setWbsGlassMaximized(maximized: boolean): void {
  if (document.body) document.body.dataset.wbsgMax = maximized ? "1" : "0";
}

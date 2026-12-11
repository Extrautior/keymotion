import { Keyboard, Loader2 } from "lucide-react";
import { useEffect, useState } from "react";
import type { KeyboardInfo } from "../bindings/KeyboardInfo";
import type { KeyboardSettingsState } from "../bindings/KeyboardSettingsState";
import type { KeyboardSettingsValues } from "../bindings/KeyboardSettingsValues";
import { friendlyError } from "../lib/errors";
import { applyKeyboardSettings, getKeyboardSettings } from "../lib/ipc";
import { useT, tNow, type MessageKey } from "../lib/i18n";
import { Row } from "./BackupCard";
import { Segmented } from "./controls";

type Status = { kind: "idle" | "busy" | "ok" } | { kind: "error"; message: string };
type Sleep = "0" | "1" | "2" | "3";
type Level = "1" | "2" | "3" | "4" | "5";

/** The record's values without what the UI does not edit. */
function valuesOf(s: KeyboardSettingsState): KeyboardSettingsValues {
  return {
    fnSwitch: s.fnSwitch,
    sleepTime: s.sleepTime,
    keyRespondtime: s.keyRespondtime,
    locks: [s.locks[0], s.locks[1], s.locks[2]],
  };
}

function same(a: KeyboardSettingsValues, b: KeyboardSettingsValues): boolean {
  return (
    a.fnSwitch === b.fnSwitch &&
    a.sleepTime === b.sleepTime &&
    a.keyRespondtime === b.keyRespondtime &&
    a.locks[0] === b.locks[0] &&
    a.locks[1] === b.locks[1] &&
    a.locks[2] === b.locks[2]
  );
}

/**
 * The keyboard's own options (Fn switch, sleep, key response and the three
 * shortcut locks), written over the 2.4 GHz receiver as one stored write.
 * The keyboard has no read-back, so the card shows this app's record; until
 * the user applies something it shows AJAZZ's defaults, marked unconfirmed.
 * Over the cable the frame is not verified yet: the card explains that and
 * the Apply button stays disabled.
 */
export function KeyboardSettingsCard({ kb }: { kb: KeyboardInfo }) {
  const t = useT();
  const wireless = kb.connection === "dongle";
  const [state, setState] = useState<KeyboardSettingsState | null>(null);
  const [draft, setDraft] = useState<KeyboardSettingsValues | null>(null);
  const [status, setStatus] = useState<Status>({ kind: "idle" });

  useEffect(() => {
    let live = true;
    setState(null);
    setDraft(null);
    setStatus({ kind: "idle" });
    getKeyboardSettings(kb.recordId).then(
      (s) => {
        if (!live) return;
        setState(s);
        setDraft(valuesOf(s));
      },
      (e) => {
        if (live) setStatus({ kind: "error", message: friendlyError(e, tNow) });
      },
    );
    return () => {
      live = false;
    };
  }, [kb.recordId]);

  const change = (patch: Partial<KeyboardSettingsValues>) => {
    setDraft((d) => (d ? { ...d, ...patch } : d));
    setStatus({ kind: "idle" });
  };

  const changed = draft !== null && (state === null || !same(draft, valuesOf(state)));

  const apply = async () => {
    if (!draft) return;
    setStatus({ kind: "busy" });
    try {
      const saved = await applyKeyboardSettings(draft);
      setState(saved);
      setDraft(valuesOf(saved));
      setStatus({ kind: "ok" });
    } catch (e) {
      setStatus({ kind: "error", message: friendlyError(e, t) });
    }
  };

  const sleepOptions: { value: Sleep; label: string }[] = [
    { value: "0", label: t("settings.keyboard.sleep.never") },
    { value: "1", label: t("settings.keyboard.sleep.min1") },
    { value: "2", label: t("settings.keyboard.sleep.min5") },
    { value: "3", label: t("settings.keyboard.sleep.min30") },
  ];
  const levels: Level[] = ["1", "2", "3", "4", "5"];
  const level = draft ? (String(draft.keyRespondtime) as Level) : "2";
  const locks: [boolean, string][] = draft
    ? [
        [draft.locks[0], t("settings.keyboard.lock.alttab")],
        [draft.locks[1], t("settings.keyboard.lock.altf4")],
        [draft.locks[2], t("settings.keyboard.lock.win")],
      ]
    : [];

  return (
    <section className="card flex flex-col gap-4 p-5" data-keyboard-settings>
      <div className="flex flex-wrap items-center justify-between gap-3">
        <h2 className="eyebrow flex items-center gap-2">
          <Keyboard size={16} strokeWidth={1.6} aria-hidden />
          {t("settings.keyboard.title")}
        </h2>
        <span className="rounded-full border border-line px-2.5 py-0.5 text-[11px] text-ink-2">
          {wireless ? t("settings.keyboard.wireless") : t("settings.keyboard.cable")}
        </span>
      </div>
      <p className="text-[12.5px] leading-relaxed text-ink-2">
        {wireless ? t("settings.keyboard.desc") : t("settings.keyboard.cableHint")}
      </p>
      {state?.source === "assumed-default" && (
        <p className="text-[12px] text-ink-3">{t("settings.keyboard.unconfirmed")}</p>
      )}

      <div className="rows">
        <Row label={t("settings.keyboard.sleep")}>
          <Segmented<Sleep>
            label={t("settings.keyboard.sleep")}
            value={draft ? (String(draft.sleepTime) as Sleep) : "2"}
            onChange={(v) => change({ sleepTime: Number(v) })}
            options={sleepOptions}
            disabled={!draft || !wireless}
          />
        </Row>
        <Row
          label={t("settings.keyboard.response")}
          hint={t(`settings.keyboard.response.${level}` as MessageKey)}
        >
          <Segmented<Level>
            label={t("settings.keyboard.response")}
            value={level}
            onChange={(v) => change({ keyRespondtime: Number(v) })}
            options={levels.map((v) => ({ value: v, label: v }))}
            disabled={!draft || !wireless}
          />
        </Row>
        <Row label={t("settings.keyboard.fn")} hint={t("settings.keyboard.fn.hint")}>
          <Segmented<"momentary" | "toggle">
            label={t("settings.keyboard.fn")}
            value={draft?.fnSwitch ? "toggle" : "momentary"}
            onChange={(v) => change({ fnSwitch: v === "toggle" ? 1 : 0 })}
            options={[
              { value: "momentary", label: t("settings.keyboard.fn.momentary") },
              { value: "toggle", label: t("settings.keyboard.fn.toggle") },
            ]}
            disabled={!draft || !wireless}
          />
        </Row>
        <div className="row row-tall">
          <div className="row-text">
            <span className="row-title">{t("settings.keyboard.locks")}</span>
            <span className="row-desc">{t("settings.keyboard.locks.hint")}</span>
          </div>
          <div className="row-end flex flex-wrap justify-end gap-x-5 gap-y-2">
            {locks.map(([on, label], index) => (
              <label key={label} className="flex items-center gap-2 text-[13px]">
                <input
                  type="checkbox"
                  className="h-4 w-4 accent-[var(--signal)]"
                  checked={on}
                  disabled={!draft || !wireless}
                  onChange={(e) => {
                    if (!draft) return;
                    const next: [boolean, boolean, boolean] = [draft.locks[0], draft.locks[1], draft.locks[2]];
                    next[index] = e.target.checked;
                    change({ locks: next });
                  }}
                />
                {label}
              </label>
            ))}
          </div>
        </div>
      </div>

      <div className="flex flex-wrap items-center justify-between gap-3">
        <p className="max-w-[52ch] text-[12px] leading-relaxed text-ink-3">
          {wireless ? t("settings.keyboard.oneWrite") : t("settings.keyboard.cableHint")}
        </p>
        <div className="flex items-center gap-3">
          <span aria-live="polite" className="text-[12px]">
            {status.kind === "ok" && <span className="text-ok">{t("settings.keyboard.saved")}</span>}
            {status.kind === "error" && <span className="text-danger">{status.message}</span>}
          </span>
          <button
            type="button"
            onClick={() => void apply()}
            disabled={!wireless || !changed || status.kind === "busy"}
            title={wireless ? undefined : t("settings.keyboard.cableHint")}
            className="btn-primary shrink-0"
          >
            {status.kind === "busy" && <Loader2 size={15} className="animate-spin" />}
            {status.kind === "busy" ? t("settings.keyboard.applying") : t("settings.keyboard.apply")}
          </button>
        </div>
      </div>
    </section>
  );
}

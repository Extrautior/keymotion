import { AlertTriangle, Ban, Info, Keyboard, Lock, Mouse, Radio, RotateCcw, Usb } from "lucide-react";
import { useEffect, useMemo, useState, type KeyboardEvent, type ReactNode } from "react";
import type { KeyActionInfo } from "../bindings/KeyActionInfo";
import type { KeyActionSupport } from "../bindings/KeyActionSupport";
import type { KeyboardInfo } from "../bindings/KeyboardInfo";
import type { KeyGeo } from "../bindings/KeyGeo";
import type { KeymapCatalog } from "../bindings/KeymapCatalog";
import type { KeyUsageGroup } from "../bindings/KeyUsageGroup";
import type { KeymapLayer } from "../bindings/KeymapLayer";
import { ActionBar } from "../components/ActionBar";
import { InfoBar, Segmented, Tabs } from "../components/controls";
import { KeyboardView, type Legend } from "../components/KeyboardView";
import { KeyboardNotices } from "../components/KeyboardNotices";
import { useWriteBlock } from "../lib/aa";
import { friendlyError } from "../lib/errors";
import { getKeymapCatalog } from "../lib/ipc";
import { useAgo, useT, type MessageKey } from "../lib/i18n";
import { FN_USAGE, normalize, sameAction, usageAction, useKeymap, type LayerMap } from "../lib/keymap";
import { actionShort, actionText, MEDIA_ICONS, MOD_TOGGLES, usageShort, type MacroNames } from "../lib/keymapLabels";
import { dirtySlots, useMacros } from "../lib/macros";
import { layoutLabel, useLayout, useLayoutLabel } from "../lib/layout";
import { useApp } from "../lib/store";
import type { MacroPlayMode } from "../bindings/MacroPlayMode";

type Category = "keys" | "media" | "mouse" | "macro" | "special";

/** Names of the macros being edited, for key legends and the panel. */
function useMacroNames(): MacroNames {
  const draft = useMacros((s) => s.draft);
  return useMemo(() => (slot: number) => draft[slot]?.name || undefined, [draft]);
}

const GROUPS: KeyUsageGroup[] = ["letter", "digit", "function", "editing", "navigation", "symbol", "keypad", "modifier"];

let catalogCache: Promise<KeymapCatalog> | null = null;

function useCatalog(): KeymapCatalog | null {
  const [catalog, setCatalog] = useState<KeymapCatalog | null>(null);
  useEffect(() => {
    catalogCache ??= getKeymapCatalog();
    let live = true;
    catalogCache.then((c) => live && setCatalog(c)).catch(console.error);
    return () => {
      live = false;
    };
  }, []);
  return catalog;
}

export function Keymap({ kb }: { kb: KeyboardInfo }) {
  const t = useT();
  const usb = kb.connection === "usb" && kb.hasCommandChannel && kb.features.includes("keymap");
  // Behind the 2.4 GHz receiver both layers are editable: only the changed
  // keys are sent, and more than 16 changes send the whole layer at once.
  const wireless = kb.connection === "dongle" && kb.features.includes("keymap");
  const canEdit = usb || wireless;
  const catalog = useCatalog();
  const { layer, setLayer, saved, selected, select, recordId, save, discard } = useKeymap();
  const loaded = saved !== null && recordId === kb.recordId;
  const keys = kb.geometry?.keys ?? [];
  const selectedKey = keys.find((k) => k.led === selected) ?? null;
  const changed = useKeymap((s) => countChanges(s.draft, s.saved));
  const writtenMs = useKeymap((s) => s.writtenMs);
  const assumeFactory = useKeymap((s) => s.assumeFactory);
  const [assumeError, setAssumeError] = useState<string | null>(null);
  const confirmFactory = async () => {
    setAssumeError(null);
    try {
      await assumeFactory();
    } catch (e) {
      setAssumeError(friendlyError(e, t));
    }
  };
  const writeBlock = useWriteBlock(kb);
  // No record of the layout (a first save, or a layer never written): over
  // the receiver the keyboard cannot report it, so the user can confirm the
  // factory layout instead of taking the cable once.
  const noRecord = wireless && loaded && (writtenMs.base === null || writtenMs.fn === null);
  const needsDefault = noRecord && changed > 0;
  const blocked = needsDefault ? t("km.assume.blocked") : writeBlock;

  return (
    <div className="@container flex flex-col gap-5">
      <header>
        <h1 className="page-title">{t("nav.keymap")}</h1>
        <p className="page-desc">{t("km.eyebrow")}</p>
        <Tabs
          className="mt-3.5"
          label={t("nav.keymap")}
          value={layer}
          onChange={setLayer}
          options={[
            { value: "base", label: t("km.layer.base") },
            { value: "fn", label: t("km.layer.fn") },
          ]}
        />
      </header>

      {!canEdit && (
        <InfoBar tone="warn" icon={<Usb size={20} strokeWidth={1.6} />} title={t("km.needsUsb")} data="usb" />
      )}
      {wireless && (
        <InfoBar icon={<Radio size={20} strokeWidth={1.6} />} title={t("km.wireless")} data="wireless" />
      )}
      {needsDefault && (
        <InfoBar
          tone="warn"
          icon={<AlertTriangle size={20} strokeWidth={1.6} />}
          title={t("km.assume.title")}
          data="assume"
          actions={
            <button type="button" className="btn-primary" onClick={() => void confirmFactory()}>
              {t("km.assume.confirm")}
            </button>
          }
        >
          {t("km.assume.body")}
        </InfoBar>
      )}
      {assumeError && <InfoBar tone="error" title={assumeError} data="assume-error" />}
      <KeyboardNotices kb={kb} />

      <Plate kb={kb} layer={layer} catalog={catalog} onSelect={select} selected={selected} />

      <div className="grid grid-cols-1 items-start gap-5 @4xl:grid-cols-[minmax(0,1fr)_340px]">
        <Picker
          layer={layer}
          catalog={catalog}
          keyGeo={selectedKey}
          disabled={!loaded}
          support={kb.limits.keyActions}
        />
        <div className="flex flex-col gap-5 @4xl:sticky @4xl:top-4">
          <SelectedCard layer={layer} catalog={catalog} keyGeo={selectedKey} />
          <LayerCard layer={layer} />
        </div>
      </div>

      <KeyTester />

      <ActionBar
        changes={changed > 0 ? t("bar.keysChanged", { count: changed }) : null}
        blocked={blocked}
        canSave={canEdit && loaded}
        onSave={save}
        onRevert={discard}
      />
    </div>
  );
}

/** One empty list, so a keyboard without geometry keeps the memo below stable. */
const NO_KEYS: readonly KeyGeo[] = [];

function Plate({
  kb,
  layer,
  catalog,
  selected,
  onSelect,
}: {
  kb: KeyboardInfo;
  layer: KeymapLayer;
  catalog: KeymapCatalog | null;
  selected: number | null;
  onSelect: (led: number | null) => void;
}) {
  const t = useT();
  const draft = useKeymap((s) => s.draft[layer]);
  const saved = useKeymap((s) => s.saved?.[layer] ?? null);
  const fixed = useKeymap((s) => s.fixed[layer]);
  const builtin = useKeymap((s) => s.builtin[layer]);
  const keys = kb.geometry?.keys ?? NO_KEYS;
  const names = useMacroNames();
  const layoutMap = useLayout((s) => s.map);

  // Reassigned keys get an orange edge (a red one when turned off), keys
  // not saved yet a dot; the change count is in the bar below.
  const { legends, classes } = useMemo(() => {
    const layout = (hid: number) => layoutLabel(layoutMap, hid);
    const legends: Record<number, Legend> = {};
    const classes: Record<number, string> = {};
    for (const k of keys) {
      const a = draft[k.led];
      const cls: string[] = [];
      if (fixed.includes(k.led)) {
        // Set in another program, or the keyboard's own function: shown as
        // such, not editable.
        const own = builtin.includes(k.led);
        legends[k.led] = { main: own ? "ƒ" : "•••", text: t(own ? "km.builtin.title" : "km.fixed.title"), sub: k.label };
        classes[k.led] = own ? "is-locked" : "is-mapped is-locked";
        continue;
      }
      if (a) {
        legends[k.led] = {
          main: actionShort(a, catalog, layout),
          text: actionText(a, catalog, t, names, layout),
          sub: k.label,
        };
        cls.push(a.kind === "disabled" ? "is-blocked" : "is-mapped");
      }
      if (k.hid === FN_USAGE) cls.push("is-locked");
      else if (saved && !sameAction(a, saved[k.led])) cls.push("is-pending");
      if (cls.length) classes[k.led] = cls.join(" ");
    }
    return { legends, classes };
  }, [keys, draft, saved, fixed, builtin, catalog, t, names, layoutMap]);

  const selectedSet = useMemo(() => new Set(selected === null ? [] : [selected]), [selected]);

  return (
    <section
      onPointerDown={(e) => {
        if (!(e.target as HTMLElement).closest(".kb-key")) onSelect(null);
      }}
      className="relative overflow-hidden rounded-lg border border-line p-4"
      style={{ background: "var(--plate)" }}
    >
      {kb.geometry && (
        <KeyboardView
          geometry={kb.geometry}
          battery={kb.battery?.percent ?? null}
          connection={kb.connection}
          look="plain"
          legends={legends}
          keyClass={classes}
          selected={selectedSet}
          tool="select"
          onKeyAction={(led, action) => {
            if (action === "press") onSelect(led === selected ? null : led);
          }}
        />
      )}
      <div className="mt-3 flex items-center gap-4 text-[12px] text-[#a9a59e]">
        <span className="flex items-center gap-2">
          <Keyboard size={13} />
          {t(layer === "base" ? "km.layer.base.caption" : "km.layer.fn.caption")}
        </span>
      </div>
    </section>
  );
}

/** Assign the selected key, normalising "a key sends itself" to the default. */
function useAssign(layer: KeymapLayer, keyGeo: KeyGeo | null) {
  const assign = useKeymap((s) => s.assign);
  const fixed = useKeymap((s) => s.fixed[layer]);
  return (action: KeyActionInfo) => {
    if (!keyGeo || keyGeo.hid === FN_USAGE || fixed.includes(keyGeo.led)) return;
    assign(keyGeo.led, normalize(layer, keyGeo.hid, action));
  };
}

function Picker({
  layer,
  catalog,
  keyGeo,
  disabled,
  support,
}: {
  layer: KeymapLayer;
  catalog: KeymapCatalog | null;
  keyGeo: KeyGeo | null;
  disabled: boolean;
  /** The actions this keyboard takes besides the common ones. */
  support: KeyActionSupport;
}) {
  const t = useT();
  const [category, setCategory] = useState<Category>("keys");
  const layout = useLayoutLabel();
  const [mods, setMods] = useState(0);
  const current = useKeymap((s) => (keyGeo ? s.draft[layer][keyGeo.led] : undefined));
  const assignRaw = useAssign(layer, keyGeo);
  const setElsewhere = useKeymap((s) => !!keyGeo && s.fixed[layer].includes(keyGeo.led));
  const locked = keyGeo?.hid === FN_USAGE || setElsewhere;
  const off = disabled || !keyGeo || locked || !catalog;

  // A new key starts without "held with" modifiers.
  useEffect(() => setMods(0), [keyGeo?.led]);

  const assign = (a: KeyActionInfo) => {
    assignRaw(a);
    setMods(0);
  };
  const isCurrent = (a: KeyActionInfo) => !off && !!keyGeo && sameAction(normalize(layer, keyGeo.hid, a), current);

  const chip = (active: boolean) =>
    `flex h-8 min-w-9 items-center justify-center gap-1.5 rounded-lg border px-2.5 text-[13px] transition-colors disabled:cursor-not-allowed ${
      active
        ? "border-signal bg-signal/15 text-ink"
        : "border-line bg-surface-2 text-ink-2 hover:border-line-strong hover:text-ink"
    }`;

  return (
    <section className={`card flex flex-col gap-4 p-5 ${off ? "opacity-60" : ""}`} aria-disabled={off}>
      <div className="flex items-center justify-between gap-4">
        <div className="eyebrow">{t("km.target")}</div>
        <Segmented
          label={t("km.target")}
          value={category}
          onChange={setCategory}
          disabled={!catalog}
          options={[
            { value: "keys", label: t("km.cat.keys") },
            { value: "media", label: t("km.cat.media") },
            { value: "mouse", label: t("km.cat.mouse") },
            { value: "macro", label: t("km.cat.macro") },
            { value: "special", label: t("km.cat.special") },
          ]}
        />
      </div>

      {!keyGeo && (
        <p className="flex items-center gap-2 text-[13px] text-ink-2">
          <Info size={14} className="shrink-0 text-ink-3" />
          {t("km.selectHint")}
        </p>
      )}

      {category === "keys" && catalog && (
        <div className="flex flex-col gap-4">
          <div className="flex flex-wrap items-center gap-2 rounded-lg border border-line bg-bg-raise px-3 py-2.5">
            <span className="mr-1 text-[12px] font-medium">{t("km.with")}</span>
            {MOD_TOGGLES.map((m) => (
              <button
                key={m.bit}
                type="button"
                aria-pressed={(mods & m.bit) !== 0}
                disabled={off}
                onClick={() => setMods(mods ^ m.bit)}
                className={chip((mods & m.bit) !== 0)}
              >
                {m.name}
              </button>
            ))}
            <span className="ml-auto text-[11px] text-ink-3">{t("km.with.hint")}</span>
          </div>
          {GROUPS.map((g) => {
            const items = catalog.keys.filter((k) => k.group === g);
            return (
              <div key={g} className="flex flex-col gap-2">
                <div className="text-[12px] font-semibold text-ink-3">
                  {t(`km.group.${g}` as MessageKey)}
                </div>
                <div className="flex flex-wrap gap-1.5">
                  {items.map((u) => {
                    const a = usageAction(u.code, mods);
                    return (
                      <button
                        key={u.code}
                        type="button"
                        disabled={off}
                        title={u.label}
                        aria-pressed={isCurrent(a)}
                        onClick={() => assign(a)}
                        className={`${chip(isCurrent(a))} num`}
                      >
                        {g === "keypad" ? usageShort(u) : (layout(u.code) ?? u.label)}
                      </button>
                    );
                  })}
                </div>
              </div>
            );
          })}
        </div>
      )}

      {category === "media" && catalog && (
        <div className="grid grid-cols-3 gap-2">
          {catalog.media.map((m) => {
            const a: KeyActionInfo = { kind: "media", usage: m.usage };
            const Icon = MEDIA_ICONS[m.id];
            return (
              <button
                key={m.usage}
                type="button"
                disabled={off}
                aria-pressed={isCurrent(a)}
                onClick={() => assign(a)}
                className={`${chip(isCurrent(a))} h-10 justify-start`}
              >
                {Icon && <Icon size={15} />}
                <span className="truncate">{t(`km.media.${m.id}` as MessageKey)}</span>
              </button>
            );
          })}
        </div>
      )}

      {category === "mouse" && catalog && (
        <div className="grid grid-cols-3 gap-2">
          {[
            ...catalog.mouse
              .filter((b) => b !== "double-click" || support.doubleClick)
              .map((b) => ({ a: { kind: "mouse", button: b } as KeyActionInfo, key: `mouse.${b}` })),
            { a: { kind: "wheel", up: true } as KeyActionInfo, key: "wheel.up" },
            { a: { kind: "wheel", up: false } as KeyActionInfo, key: "wheel.down" },
          ].map(({ a, key }) => (
            <button
              key={key}
              type="button"
              disabled={off}
              aria-pressed={isCurrent(a)}
              onClick={() => assign(a)}
              className={`${chip(isCurrent(a))} h-10 justify-start`}
            >
              <Mouse size={15} />
              <span className="truncate">{t(`km.${key}` as MessageKey)}</span>
            </button>
          ))}
        </div>
      )}

      {category === "macro" && (
        <MacroPicker
          off={off}
          current={current}
          assign={assign}
          isCurrent={isCurrent}
          chip={chip}
          keyLed={keyGeo?.led}
          hold={support.holdMacro}
        />
      )}

      {category === "special" && (
        <div className="grid grid-cols-2 gap-2">
          {(
            [
              { a: { kind: "default" }, label: "km.default", hint: "km.default.hint", icon: <RotateCcw size={15} /> },
              { a: { kind: "disabled" }, label: "km.disabled", hint: "km.disabled.hint", icon: <Ban size={15} /> },
            ] as { a: KeyActionInfo; label: MessageKey; hint: MessageKey; icon: ReactNode }[]
          )
            .filter(({ a }) => a.kind !== "disabled" || support.disabled)
            .map(({ a, label, hint, icon }) => (
            <button
              key={label}
              type="button"
              disabled={off}
              aria-pressed={isCurrent(a)}
              onClick={() => assign(a)}
              className={`${chip(isCurrent(a))} h-auto flex-col items-start gap-1 py-2.5 text-left`}
            >
              <span className="flex items-center gap-1.5 font-medium text-ink">
                {icon}
                {t(label)}
              </span>
              <span className="text-[12px] text-ink-3">{t(hint)}</span>
            </button>
          ))}
        </div>
      )}
    </section>
  );
}

const PLAY_MODES: { value: MacroPlayMode; label: MessageKey }[] = [
  { value: "once", label: "km.play.once" },
  { value: "times", label: "km.play.times" },
  { value: "toggle", label: "km.play.toggle" },
  { value: "hold", label: "km.play.hold" },
];

/** Pick a macro and how the key plays it. */
function MacroPicker({
  off,
  current,
  assign,
  isCurrent,
  chip,
  keyLed,
  hold,
}: {
  off: boolean;
  current: KeyActionInfo | undefined;
  assign: (a: KeyActionInfo) => void;
  isCurrent: (a: KeyActionInfo) => boolean;
  chip: (active: boolean) => string;
  keyLed: number | undefined;
  /** The keyboard plays a macro while its key is held. */
  hold: boolean;
}) {
  const t = useT();
  const draft = useMacros((s) => s.draft);
  const dirtyKey = useMacros((s) => dirtySlots(s).join(","));
  const dirty = new Set(dirtyKey ? dirtyKey.split(",").map(Number) : []);
  const setPage = useApp((s) => s.setPage);
  const [mode, setMode] = useState<MacroPlayMode>("once");
  const [count, setCount] = useState(2);

  // Show how the selected key plays its macro now.
  useEffect(() => {
    if (current?.kind === "macro") {
      setMode(current.mode);
      if (current.mode === "times") setCount(current.count);
    } else {
      setMode("once");
    }
    // Only when another key is selected.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [keyLed]);

  const action = (slot: number): KeyActionInfo => ({
    kind: "macro",
    slot,
    mode,
    count: mode === "times" ? Math.min(255, Math.max(1, count)) : 1,
  });
  const macros = draft.map((m, slot) => ({ m, slot })).filter((x) => x.m !== null);

  if (macros.length === 0) {
    return (
      <div className="flex items-center justify-between gap-3 rounded-lg border border-line bg-bg-raise px-4 py-3 text-[13px] text-ink-2">
        {t("km.macro.none")}
        <button
          type="button"
          onClick={() => setPage("macros")}
          className="btn-secondary shrink-0"
        >
          {t("km.macro.go")}
        </button>
      </div>
    );
  }

  return (
    <div className="flex flex-col gap-4">
      <div className="flex flex-wrap items-center gap-3">
        <span className="text-[12px] font-medium">{t("km.play")}</span>
        <Segmented
          label={t("km.play")}
          value={mode}
          onChange={(m) => {
            setMode(m);
            // Re-assign with the new mode when the key already plays a macro.
            if (current?.kind === "macro" && !off)
              assign({ ...current, mode: m, count: m === "times" ? Math.min(255, Math.max(1, count)) : 1 });
          }}
          disabled={off}
          options={PLAY_MODES.filter((p) => p.value !== "hold" || hold).map((p) => ({ value: p.value, label: t(p.label) }))}
        />
        {mode === "times" && (
          <label className="flex items-center gap-1.5 text-[12px] text-ink-2">
            <input
              type="number"
              min={1}
              max={255}
              value={count}
              disabled={off}
              onChange={(e) => {
                const n = Math.min(255, Math.max(1, Number(e.target.value) || 1));
                setCount(n);
                if (current?.kind === "macro" && current.mode === "times" && !off) assign({ ...current, count: n });
              }}
              className="num h-8 w-16 rounded-lg border border-line bg-surface px-2 text-right outline-none focus:border-signal"
            />
            {t("km.play.count", { count })}
          </label>
        )}
      </div>
      <div className="grid grid-cols-2 gap-2">
        {macros.map(({ m, slot }) => {
          const a = action(slot);
          return (
            <button
              key={slot}
              type="button"
              disabled={off}
              aria-pressed={isCurrent(a)}
              onClick={() => assign(a)}
              className={`${chip(isCurrent(a))} h-10 justify-start`}
            >
              <span className="num rounded-md bg-bg-raise px-1.5 text-[11px] text-ink-3">M{slot + 1}</span>
              <span className="truncate">{m?.name || t("mc.unnamed")}</span>
              {dirty.has(slot) && <span className="ml-auto text-[11px] text-signal">{t("km.macro.unsaved")}</span>}
            </button>
          );
        })}
      </div>
    </div>
  );
}

function SelectedCard({
  layer,
  catalog,
  keyGeo,
}: {
  layer: KeymapLayer;
  catalog: KeymapCatalog | null;
  keyGeo: KeyGeo | null;
}) {
  const t = useT();
  const action = useKeymap((s) => (keyGeo ? s.draft[layer][keyGeo.led] : undefined));
  const setElsewhere = useKeymap((s) => !!keyGeo && s.fixed[layer].includes(keyGeo.led));
  const builtin = useKeymap((s) => !!keyGeo && s.builtin[layer].includes(keyGeo.led));
  // Its default never comes back: no reset.
  const pinned = useKeymap((s) => !!keyGeo && s.pinned[layer].includes(keyGeo.led));
  const assign = useAssign(layer, keyGeo);
  const names = useMacroNames();
  const layout = useLayoutLabel();
  if (!keyGeo) return null;
  const locked = keyGeo.hid === FN_USAGE;
  const own = layer === "base" ? t("km.ownFunction") : t("km.fnDefault");
  if (setElsewhere) {
    return (
      <section className="card flex flex-col gap-3 p-5" data-key-fixed>
        <div className="eyebrow">{t("km.selected")}</div>
        <div className="flex items-center gap-3">
          <span className="num flex h-11 min-w-11 items-center justify-center rounded-lg border border-line-strong bg-surface-2 px-2.5 text-[14px] font-semibold">
            {keyGeo.label || "␣"}
          </span>
          <span className="text-ink-3">→</span>
          <span className="font-display text-[17px] font-semibold">{t(builtin ? "km.builtin.title" : "km.fixed.title")}</span>
        </div>
        <p className="flex gap-2 text-[12px] text-ink-2">
          <Lock size={14} className="mt-0.5 shrink-0" />
          {t(builtin ? "km.builtin.note" : "km.fixed.note")}
        </p>
      </section>
    );
  }
  return (
    <section className="card flex flex-col gap-3 p-5">
      <div className="eyebrow">{t("km.selected")}</div>
      <div className="flex items-center gap-3">
        <span className="num flex h-11 min-w-11 items-center justify-center rounded-lg border border-line-strong bg-surface-2 px-2.5 text-[14px] font-semibold">
          {keyGeo.label || "␣"}
        </span>
        <span className="text-ink-3">→</span>
        <span className="font-display text-[17px] font-semibold">
          {locked ? "Fn" : action ? actionText(action, catalog, t, names, layout) : own}
        </span>
      </div>
      {locked ? (
        <p className="flex gap-2 text-[12px] text-ink-2">
          <Lock size={14} className="mt-0.5 shrink-0" />
          {t("km.fnLocked")}
        </p>
      ) : (
        action &&
        !pinned && (
          <button
            type="button"
            onClick={() => assign({ kind: "default" })}
            className="flex items-center gap-1.5 self-start text-[12px] text-ink-3 hover:text-ink"
          >
            <RotateCcw size={12} />
            {t("km.resetKey")}
          </button>
        )
      )}
    </section>
  );
}

/** About the layer: how the app knows it, the Fn caveat, and a reset. */
function LayerCard({ layer }: { layer: KeymapLayer }) {
  const t = useT();
  const ago = useAgo();
  const layerEmpty = useKeymap((s) => Object.keys(s.draft[layer]).length === 0);
  const writtenMs = useKeymap((s) => s.writtenMs[layer]);
  const readMs = useKeymap((s) => s.readMs);
  const resetLayer = useKeymap((s) => s.resetLayer);

  return (
    <section className="card flex flex-col gap-3 p-5 text-[12px] text-ink-2">
      {layer === "fn" && (
        <p className="flex gap-2 rounded-lg border border-warn/30 bg-warn/10 p-3">
          <AlertTriangle size={14} className="mt-0.5 shrink-0 text-warn" />
          {t("km.fnNote")}
        </p>
      )}
      <p className="flex gap-2" data-keymap-source={readMs ? "keyboard" : "record"}>
        <Info size={14} className="mt-0.5 shrink-0 text-ink-3" />
        {readMs ? (
          // "AA": the keyboard reports its keymap.
          <span>
            {t("km.readNote.aa")} <span className="text-ink-3">{t("km.record.read", { ago: ago(readMs) })}</span>
          </span>
        ) : (
          <span>
            {t("km.readNote")}{" "}
            <span className="text-ink-3">
              {writtenMs ? t("km.record.at", { ago: ago(writtenMs) }) : t("km.record.never")}
            </span>
          </span>
        )}
      </p>
      <div className="border-t border-line pt-3">
        <button
          type="button"
          disabled={layerEmpty}
          onClick={() => resetLayer(layer)}
          className="flex items-center gap-1.5 text-[12px] text-ink-2 hover:text-ink disabled:cursor-not-allowed disabled:text-ink-3"
        >
          <RotateCcw size={12} />
          {t("km.resetLayer")}
        </button>
      </div>
    </section>
  );
}

function countChanges(draft: Record<KeymapLayer, LayerMap>, saved: Record<KeymapLayer, LayerMap> | null): number {
  if (!saved) return 0;
  let n = 0;
  for (const l of ["base", "fn"] as const) {
    const leds = new Set([...Object.keys(draft[l]), ...Object.keys(saved[l])].map(Number));
    for (const led of leds) if (!sameAction(draft[l][led], saved[l][led])) n += 1;
  }
  return n;
}

/** Media keys as the browser names them (KeyboardEvent.key). */
const BROWSER_MEDIA: Record<string, string> = {
  MediaPlayPause: "play-pause",
  MediaTrackNext: "next",
  MediaTrackPrevious: "previous",
  MediaStop: "stop",
  AudioVolumeUp: "volume-up",
  AudioVolumeDown: "volume-down",
  AudioVolumeMute: "mute",
  LaunchMediaPlayer: "media-player",
  LaunchMail: "mail",
  LaunchApplication2: "calculator",
  LaunchApplication1: "my-computer",
  BrowserHome: "browser-home",
  BrowserBack: "browser-back",
  BrowserForward: "browser-forward",
  BrowserStop: "browser-stop",
  BrowserRefresh: "browser-refresh",
  BrowserFavorites: "browser-favorites",
  BrowserSearch: "browser-search",
};

const MOUSE_BUTTONS = ["left", "middle", "right", "back", "forward"] as const;

/** Shows what reaches Windows when keys are pressed, to check a new keymap. */
function KeyTester() {
  const t = useT();
  const [events, setEvents] = useState<{ id: number; text: string }[]>([]);
  const push = (text: string) => setEvents((list) => [{ id: performance.now(), text }, ...list].slice(0, 24));
  const keyText = (e: KeyboardEvent) => {
    const media = BROWSER_MEDIA[e.key];
    if (media) return t(`km.media.${media}` as MessageKey);
    const mods = [e.ctrlKey && "Ctrl", e.shiftKey && "Shift", e.altKey && "Alt", e.metaKey && "Win"].filter(Boolean);
    const isMod = ["Control", "Shift", "Alt", "Meta"].includes(e.key);
    const name = e.key.length === 1 ? e.key.toUpperCase() : e.key === " " ? "Space" : e.key;
    return isMod ? (e.code.endsWith("Right") ? `R ${name}` : name) : [...mods, name].join(" + ");
  };
  return (
    <section className="card flex flex-col gap-3 p-5">
      <div className="flex items-baseline justify-between">
        <div className="eyebrow">{t("km.test.title")}</div>
        <span className="text-[12px] text-ink-3">{t("km.test.hint")}</span>
      </div>
      <div
        tabIndex={0}
        role="textbox"
        aria-label={t("km.test.title")}
        onKeyDown={(e) => {
          if (e.key === "Tab") return;
          e.preventDefault();
          if (!e.repeat) push(keyText(e));
        }}
        onMouseDown={(e) => {
          if (e.button !== 0) e.preventDefault();
          push(`${t("km.test.mouse")} ${t(`km.mouse.${MOUSE_BUTTONS[e.button] ?? "left"}` as MessageKey)}`);
        }}
        onAuxClick={(e) => e.preventDefault()}
        onContextMenu={(e) => e.preventDefault()}
        onWheel={(e) => push(`${t("km.test.wheel")} ${e.deltaY < 0 ? "↑" : "↓"}`)}
        className="flex min-h-14 flex-wrap items-center gap-1.5 rounded-lg border border-dashed border-line-strong bg-bg-raise px-3 py-2.5 outline-none focus:border-signal"
      >
        {events.length === 0 ? (
          <span className="text-[13px] text-ink-3">{t("km.test.empty")}</span>
        ) : (
          events.map((ev, i) => (
            <span
              key={ev.id}
              className={`num rounded-lg border px-2 py-1 text-[12px] ${
                i === 0 ? "border-signal bg-signal/15 text-ink" : "border-line text-ink-2"
              }`}
            >
              {ev.text}
            </span>
          ))
        )}
      </div>
    </section>
  );
}

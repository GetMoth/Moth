import { useEffect, useMemo, useRef, useState } from "react";
import type { OptionRow } from "../../bindings/OptionRow";
import { Dialog } from "../../components/Dialog";
import { Icon } from "../../components/Icon";
import { Input } from "../../components/Input";
import { useLayer } from "../../shell/context";
import { LAYER_RANK } from "../../pad/promptRegistry";
import { promptsFor } from "../../pad/prompts";
import { listKeys, useLineNav } from "../../pad/useLineNav";
import { usePrompts } from "../../pad/usePrompts";
import { t, uiLang } from "../../i18n/t";

const RTL = new Set(["ar", "he"]);

function namer(code: string): (c: string) => string {
  try {
    const names = new Intl.DisplayNames([code], { type: "language" });
    return (c) => {
      try {
        return names.of(c) ?? "";
      } catch {
        return "";
      }
    };
  } catch {
    return () => "";
  }
}

const cap = (s: string, code: string) => s.charAt(0).toLocaleUpperCase(code) + s.slice(1);

function deviceName(options: OptionRow["options"]): string {
  const base = (typeof navigator === "undefined" ? "" : navigator.language).toLowerCase().split(/[-_]/)[0];
  return (options.find((o) => o.value === base) ?? options.find((o) => o.value === "en"))?.label ?? "";
}

const fold = (s: string) => s.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();

export function LanguageButton({ row, onPick }: { row: OptionRow; onPick: (key: string, value: string) => void }) {
  const [open, setOpen] = useState(false);
  const current = row.options.find((o) => o.on);
  const shown = current?.hint ? `${current.label} · ${current.hint}` : (current?.label ?? "");
  return (
    <>
      <button type="button" className="btn btn-secondary st-lang-now" aria-haspopup="dialog" aria-label={`${row.label}: ${shown}`} onClick={() => setOpen(true)}>
        <span lang={current?.value === "auto" ? undefined : current?.value} dir="auto">{shown}</span>
        <Icon name="caret-right" className="st-lang-caret" />
      </button>
      {open && <LanguagePicker row={row} onClose={() => setOpen(false)} onPick={(v) => onPick(row.key, v)} />}
    </>
  );
}

export function LanguagePicker({ row, onClose, onPick }: { row: OptionRow; onClose: () => void; onPick: (value: string) => void }) {
  useLayer("choice", true, onClose);
  usePrompts("choice", promptsFor("choice"), LAYER_RANK + 1);
  const [query, setQuery] = useState("");
  const list = useRef<HTMLDivElement>(null);
  useLineNav(list, "y");
  const local = useMemo(() => namer(uiLang()), []);
  const english = useMemo(() => namer("en"), []);
  const rows = useMemo(
    () =>
      row.options.map((o) => {
        const here = o.value === "auto" ? (o.hint ? "" : deviceName(row.options)) : cap(local(o.value), uiLang());
        return { ...o, here: here && fold(here) !== fold(o.label) ? here : "", words: fold([o.label, o.hint ?? "", here, o.value === "auto" ? "" : english(o.value), o.value].join(" ")) };
      }),
    [row.options, local, english],
  );
  const q = fold(query.trim());
  const shown = q ? rows.filter((r) => r.words.includes(q)) : rows;

  useEffect(() => {
    list.current?.querySelector<HTMLElement>("[aria-selected='true']")?.focus();
  }, []);

  const pick = (value: string) => {
    onClose();
    if (!row.options.find((o) => o.value === value)?.on) onPick(value);
  };

  return (
    <Dialog title={row.label} onClose={onClose} className="st-lang" closeLabel={t("Close")}>
      <Input type="search" placeholder={t("Search")} aria-label={t("Search languages")} value={query} onChange={(e) => setQuery(e.target.value)} className="st-lang-search" />
      <div ref={list} role="listbox" aria-label={row.label} className="st-lang-list" onKeyDown={listKeys}>
        {shown.map((o) => (
          <button key={o.value} type="button" role="option" aria-selected={o.on} data-line-item="" className="st-lang-row" onClick={() => pick(o.value)}>
            <span className="st-lang-text">
              <span className="st-lang-name" lang={o.value === "auto" ? undefined : o.value} dir={RTL.has(o.value) ? "rtl" : "auto"}>
                {o.label}
              </span>
              {(o.hint ?? o.here) && <span className="st-lang-hint">{o.hint ?? o.here}</span>}
            </span>
            {o.on && <Icon name="check" className="st-lang-mark" />}
          </button>
        ))}
        {shown.length === 0 && <p className="st-lang-none">{t("No language matches “{}”.", query.trim())}</p>}
      </div>
      <p className="st-lang-note">{t("Moth reloads in the new language. Translations are drafts until a native speaker has read them.")}</p>
    </Dialog>
  );
}

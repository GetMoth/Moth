import { useEffect, useId, useMemo, useRef, useState, useSyncExternalStore, type InputHTMLAttributes, type Ref } from "react";
import { createPortal } from "react-dom";
import { Icon } from "../components/Icon";
import { usePadAction } from "../pad/usePadAction";
import { useTvKeyboard } from "../pad/useTvKeyboard";
import { useFocusTrap } from "../components/useFocusTrap";
import { useShell, type Command } from "./context";
import { filterCommands, PALETTE_MAX } from "./filterCommands";
import { useGameCommands } from "./useGameSearch";
import { t, tp } from "../i18n/t";

export function PaletteList({ items, index, onPick, onHover, id }: { items: ReadonlyArray<Command>; index: number; onPick: (c: Command) => void; onHover: (i: number) => void; id?: string }) {
  const list = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const box = list.current;
    const el = box?.querySelector<HTMLElement>('[data-active="true"]');
    if (!box || !el) return;
    if (el.offsetTop < box.scrollTop) box.scrollTop = el.offsetTop;
    else if (el.offsetTop + el.offsetHeight > box.scrollTop + box.clientHeight) box.scrollTop = el.offsetTop + el.offsetHeight - box.clientHeight;
  }, [index]);
  return (
    <div ref={list} id={id} className="m-pal-list" role="listbox" aria-label={t("Results")}>
      {items.map((c, i) => (
        <button key={c.id} id={id && `${id}-${i}`} type="button" role="option" aria-selected={i === index} className="m-pal-item" data-active={i === index} tabIndex={-1} onClick={() => onPick(c)} onMouseEnter={() => onHover(i)}>
          <span className="m-pal-lead">{c.leading ?? (c.icon && <Icon name={c.icon} size={17} />)}</span>
          <span className="m-pal-text">
            <span className="m-pal-label">{c.label}</span>
            {c.sub && <span className="m-pal-sub">{c.sub}</span>}
          </span>
          {c.hint && <span className="m-pal-hint">{c.hint}</span>}
        </button>
      ))}
      {items.length === 0 && <div className="m-pal-empty">{t("Nothing found. Add it in Library.")}</div>}
    </div>
  );
}

export type PaletteViewProps = {
  query: string;
  onQuery: (q: string) => void;
  items: ReadonlyArray<Command>;
  index: number;
  onHover: (i: number) => void;
  onPick: (c: Command) => void;
  inline?: boolean;
  ref?: Ref<HTMLDivElement>;
  /** The search box, for the on-screen keyboard (TV mode). */
  field?: Ref<HTMLInputElement>;
  fieldProps?: InputHTMLAttributes<HTMLInputElement>;
};

export function PaletteView({ query, onQuery, items, index, onHover, onPick, inline = false, ref, field, fieldProps }: PaletteViewProps) {
  const listId = useId();
  return (
    <div ref={ref} role={inline ? "group" : "dialog"} aria-modal={inline ? undefined : true} aria-label={t("Search and commands")} data-spatial={inline ? undefined : "off"} tabIndex={-1} className="m-pal">
      <div className="m-pal-search">
        <Icon name="magnifying-glass" size={18} />
        <input ref={field} role="combobox" aria-expanded aria-controls={listId} aria-autocomplete="list" aria-activedescendant={items.length ? `${listId}-${index}` : undefined} aria-label={t("Search games and actions")} placeholder={t("Search games, or type a command")} value={query} onChange={(e) => onQuery(e.target.value)} {...fieldProps} />
        <kbd>Esc</kbd>
      </div>
      <div className="m-sr-only" aria-live="polite">{tp(items.length, "{} result", "{} results")}</div>
      <PaletteList id={listId} items={items} index={index} onHover={onHover} onPick={onPick} />
    </div>
  );
}

export function CommandPalette() {
  const shell = useShell();
  const all = useSyncExternalStore(shell.commands.subscribe, shell.commands.snapshot);
  const [query, setQuery] = useState("");
  const [index, setIndex] = useState(0);
  const ref = useRef<HTMLDivElement>(null);
  const { hide, setController } = shell.palette;
  useFocusTrap(ref, hide);
  const field = useRef<HTMLInputElement>(null);
  const kb = useTvKeyboard(field, t("Search"));
  usePadAction("pad-y", () => (kb.open(), true), { overLayers: true });

  const games = useGameCommands(query, shell.openGame);
  const items = useMemo(() => {
    const found = filterCommands(all, query);
    const labels = new Set(found.map((c) => c.label));
    return [...found, ...games.filter((g) => !labels.has(g.label))].slice(0, PALETTE_MAX);
  }, [all, query, games]);
  const safe = Math.min(index, Math.max(0, items.length - 1));

  const live = useRef({ items, safe });
  useEffect(() => {
    live.current = { items, safe };
  });
  useEffect(() => {
    const run = (c: Command | undefined) => {
      if (!c) return;
      hide();
      c.run();
    };
    setController({
      move: (d) => setIndex(() => Math.max(0, Math.min(live.current.items.length - 1, live.current.safe + d))),
      run: () => run(live.current.items[live.current.safe]),
    });
    return () => setController(null);
  }, [setController, hide]);

  return createPortal(
    <div className="m-pal-backdrop" onMouseDown={(e) => e.target === e.currentTarget && hide()}>
      <PaletteView
        ref={ref}
        query={query}
        onQuery={(v) => {
          setQuery(v);
          setIndex(0);
        }}
        field={field}
        fieldProps={kb.props}
        items={items}
        index={safe}
        onHover={setIndex}
        onPick={(c) => {
          hide();
          c.run();
        }}
      />
      {kb.dialog}
    </div>,
    document.body,
  );
}

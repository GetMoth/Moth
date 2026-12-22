import { useEffect, useId, useMemo, useRef, useState, useSyncExternalStore, type InputHTMLAttributes, type ReactNode, type Ref } from "react";
import { createPortal } from "react-dom";
import { useApi } from "../api";
import type { LibraryTile } from "../bindings/LibraryTile";
import { Button } from "../components/Button";
import { Icon } from "../components/Icon";
import { useToast } from "../components/toast-context";
import { usePadAction } from "../pad/usePadAction";
import { useTvKeyboard } from "../pad/useTvKeyboard";
import { useFocusTrap } from "../components/useFocusTrap";
import { useShell, type Command } from "./context";
import { filterCommands, PALETTE_MAX } from "./filterCommands";
import { useGameCommands, type GameCommand } from "./useGameSearch";
import { useSettingsCommands } from "./useSettingsSearch";
import { usePlayGame } from "./usePlayGame";
import { messageOf } from "./useUndoable";
import { VIEW_KEYS, forgetMatching, rememberView } from "./viewCache";
import { wantDetail, wantSection } from "../screens/settings/target";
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
  actions?: ReactNode;
  ref?: Ref<HTMLDivElement>;
  /** The search box, for the on-screen keyboard (TV mode). */
  field?: Ref<HTMLInputElement>;
  fieldProps?: InputHTMLAttributes<HTMLInputElement>;
};

export function PaletteView({ query, onQuery, items, index, onHover, onPick, inline = false, actions, ref, field, fieldProps }: PaletteViewProps) {
  const listId = useId();
  return (
    <div ref={ref} role={inline ? "group" : "dialog"} aria-modal={inline ? undefined : true} aria-label={t("Search and commands")} data-spatial={inline ? undefined : "off"} tabIndex={-1} className="m-pal">
      <div className="m-pal-search">
        <Icon name="magnifying-glass" size={18} />
        <input ref={field} role="combobox" aria-expanded aria-controls={listId} aria-autocomplete="list" aria-activedescendant={items.length ? `${listId}-${index}` : undefined} aria-label={t("Search games and actions")} placeholder={t("Search games, or type a command")} value={query} onChange={(e) => onQuery(e.target.value)} {...fieldProps} />
        <kbd>Esc</kbd>
      </div>
      <div className="m-sr-only" aria-live="polite">{tp(items.length, "{} result", "{} results")}</div>
      {actions}
      <PaletteList id={listId} items={items} index={index} onHover={onHover} onPick={onPick} />
    </div>
  );
}

function isGameCommand(c: Command | undefined): c is GameCommand {
  return !!c && "tile" in c;
}

function ChosenGameActions({ tile, onPlay, onQueue, onLog }: { tile: LibraryTile; onPlay: () => void; onQueue: () => void; onLog: () => void }) {
  const queued = tile.up_next !== null;
  return (
    <div className="m-pal-actions">
      <span className="m-pal-actions-name">{tile.name}</span>
      <div className="m-pal-actions-btns">
        <Button variant="primary" size="sm" icon="play" iconFill onClick={onPlay}>
          {t("Play")}
        </Button>
        <Button variant="secondary" size="sm" icon={queued ? "check" : "list-plus"} aria-pressed={queued} aria-label={queued ? t("Remove from queue") : undefined} onClick={onQueue}>
          {tile.up_next_label ?? t("Queue")}
        </Button>
        <Button variant="secondary" size="sm" icon="clock-counter-clockwise" onClick={onLog}>
          {t("Log play")}
        </Button>
      </div>
    </div>
  );
}

export function CommandPalette() {
  const api = useApi();
  const toast = useToast();
  const shell = useShell();
  const playGame = usePlayGame();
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
  const settings = useSettingsCommands(query, (entry) => {
    wantSection(entry.sectionId);
    wantDetail(entry.detail ?? null);
    shell.go("settings", { tab: entry.groupId });
  });
  const items = useMemo(() => {
    const found = filterCommands(all, query);
    const labels = new Set(found.map((c) => c.label));
    const uniqueGames = games.filter((g) => !labels.has(g.label));
    for (const g of uniqueGames) labels.add(g.label);
    const uniqueSettings = settings.filter((s) => !labels.has(s.label));
    const reservedSettings = Math.min(3, uniqueSettings.length);
    const maxGames = Math.max(0, PALETTE_MAX - found.length - reservedSettings);
    return [...found, ...uniqueGames.slice(0, maxGames), ...uniqueSettings].slice(0, PALETTE_MAX);
  }, [all, query, games, settings]);
  const safe = Math.min(index, Math.max(0, items.length - 1));
  const active = items[safe];
  const chosen = isGameCommand(active) && !active.tile.wishlist ? active.tile : null;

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

  const actions = chosen && (
    <ChosenGameActions
      tile={chosen}
      onPlay={() => {
        hide();
        void playGame(chosen.appid, chosen.name).catch((e: unknown) => toast(messageOf(e)));
      }}
      onQueue={() => {
        const next = chosen.up_next === null;
        hide();
        void api
          .setUpNext(chosen.appid, next)
          .then((change) => {
            rememberView(api, VIEW_KEYS.library, change.library, undefined, shell.revision + 1);
            forgetMatching(api, (k) => k === VIEW_KEYS.tonight);
            shell.bumpRevision();
            toast(change.toast, {
              undo: () =>
                void api
                  .undo(change.undo)
                  .then(() => {
                    forgetMatching(api, (k) => k === VIEW_KEYS.library || k === VIEW_KEYS.tonight);
                    shell.bumpRevision();
                  }, (e: unknown) => toast(messageOf(e))),
            });
          })
          .catch((e: unknown) => toast(messageOf(e)));
      }}
      onLog={() => {
        hide();
        shell.openDialog({ kind: "log", appid: chosen.appid });
      }}
    />
  );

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
        actions={actions}
      />
      {kb.dialog}
    </div>,
    document.body,
  );
}

import { useEffect, useMemo, useRef, useState, type PointerEvent as ReactPointerEvent } from "react";
import type { LibraryView } from "../../bindings/LibraryView";
import type { SavedView } from "../../bindings/SavedView";
import type { SavedViewsView } from "../../bindings/SavedViewsView";
import { Button } from "../../components/Button";
import { Dialog } from "../../components/Dialog";
import { Icon } from "../../components/Icon";
import { NO_FILTERS, countTiles } from "./filtering";
import { filterCount, keepsLabel, sameAs, type Current, type SavedViewsState } from "./useSavedViews";
import { t } from "../../i18n/t";

type Naming = { kind: "save" } | { kind: "rename"; view: SavedView };

function NameForm({ views, naming, now, onDone, onCancel }: { views: SavedViewsView; naming: Naming; now: Current; onDone: (name: string, fail: (m: string) => void) => Promise<boolean>; onCancel: () => void }) {
  const [name, setName] = useState(naming.kind === "rename" ? naming.view.name : "");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const submit = async () => {
    setBusy(true);
    const ok = await onDone(name, setError);
    setBusy(false);
    if (ok) onCancel();
  };
  return (
    <form
      className="sv-form"
      onSubmit={(e) => {
        e.preventDefault();
        void submit();
      }}
    >
      <label className="sv-label" htmlFor="sv-name">
        {naming.kind === "rename" ? views.rename_label : views.name_label}
      </label>
      <input id="sv-name" className="input sv-input" autoFocus value={name} maxLength={60} onChange={(e) => setName(e.target.value)} aria-invalid={!!error} aria-describedby="sv-note" />
      <small id="sv-note" className={error ? "sv-error" : "sv-note"} role={error ? "alert" : undefined}>
        {error ?? (naming.kind === "save" ? keepsLabel(views, filterCount(now.filters)) : " ")}
      </small>
      <div className="sv-form-acts">
        <Button variant="ghost" type="button" onClick={onCancel}>
          {t("Cancel")}
        </Button>
        <Button variant="primary" type="submit" disabled={busy || !name.trim()}>
          {naming.kind === "rename" ? views.rename_label : views.save_label}
        </Button>
      </div>
    </form>
  );
}

/** A small panel under the chips row; Escape or a click outside closes it. */
function Pop({ children, onClose, onEscape, align, ignore }: { children: React.ReactNode; onClose: () => void; onEscape: () => void; align: number; ignore?: React.RefObject<HTMLElement | null> }) {
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const away = (e: PointerEvent) => {
      const target = e.target as Node;
      if (ref.current && !ref.current.contains(target) && !ignore?.current?.contains(target)) onClose();
    };
    const key = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.stopPropagation();
      onClose();
      onEscape();
    };
    document.addEventListener("pointerdown", away, true);
    document.addEventListener("keydown", key, true);
    return () => {
      document.removeEventListener("pointerdown", away, true);
      document.removeEventListener("keydown", key, true);
    };
  }, [onClose, onEscape, ignore]);
  return (
    <div ref={ref} className="sv-pop" style={{ insetInlineStart: align }}>
      {children}
    </div>
  );
}

export type SavedViewsProps = {
  library: LibraryView;
  saved: SavedViewsState;
  now: Current;
  phone: boolean;
  onApply: (view: SavedView | null) => void;
};

/** Saved views under the Library toolbar: one click applies a view, the ··· on the chosen one renames, moves or deletes it, and chips drag to reorder. */
export function SavedViews({ library, saved, now, phone, onApply }: SavedViewsProps) {
  const { views, active } = saved;
  const row = useRef<HTMLDivElement>(null);
  const [naming, setNaming] = useState<Naming | null>(null);
  const [menu, setMenu] = useState(false);
  const [anchor, setAnchor] = useState(0);
  const [drag, setDrag] = useState<{ id: string; ids: string[] } | null>(null);
  const moved = useRef(false);
  const more = useRef<HTMLButtonElement>(null);
  const returnTo = useRef<HTMLElement | null>(null);
  const counts = useMemo(() => new Map((views?.views ?? []).map((v) => [v.id, countTiles(library.tiles, v.filters)])), [views, library.tiles]);
  const total = useMemo(() => countTiles(library.tiles, NO_FILTERS), [library.tiles]);
  if (!views) return null;
  const list = drag ? drag.ids.map((id) => views.views.find((v) => v.id === id)).filter((v): v is SavedView => !!v) : views.views;
  const chosen = views.views.find((v) => v.id === active) ?? null;
  const changed = chosen ? !sameAs(chosen, now) : false;
  const differs = !chosen && filterCount(now.filters) > 0;
  const full = views.views.length >= views.max_views;
  const at = (el: HTMLElement | null) => {
    const box = row.current?.getBoundingClientRect();
    const r = el?.getBoundingClientRect();
    const rtl = row.current ? getComputedStyle(row.current).direction === "rtl" : false;
    setAnchor(box && r ? Math.max(0, rtl ? box.right - r.right : r.left - box.left) : 0);
  };
  const backToOpener = () => returnTo.current?.focus();
  const open = (n: Naming, el: HTMLElement | null) => {
    returnTo.current = n.kind === "rename" ? more.current : el;
    setMenu(false);
    at(el);
    setNaming(n);
  };
  const move = (id: string, step: -1 | 1) => {
    const ids = views.views.map((v) => v.id);
    const i = ids.indexOf(id);
    const j = i + step;
    if (i < 0 || j < 0 || j >= ids.length) return;
    [ids[i], ids[j]] = [ids[j]!, ids[i]!];
    saved.order(ids);
  };

  const focusMenu = (el: HTMLDivElement | null) => el?.querySelector<HTMLElement>("[role=menuitem]:not(:disabled)")?.focus();
  const menuKey = (e: React.KeyboardEvent<HTMLDivElement>) => {
    if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
    e.preventDefault();
    const items = [...e.currentTarget.querySelectorAll<HTMLElement>("[role=menuitem]:not(:disabled)")];
    if (items.length === 0) return;
    const at = items.indexOf(document.activeElement as HTMLElement);
    const step = e.key === "ArrowDown" ? 1 : -1;
    items[(at + step + items.length) % items.length]?.focus();
  };

  const press = (id: string, e: ReactPointerEvent<HTMLButtonElement>) => {
    if (e.button !== 0 || e.pointerType === "touch") return;
    const fromX = e.clientX;
    const pid = e.pointerId;
    const chip = e.currentTarget;
    let ids: string[] | null = null;
    moved.current = false;
    const over = (ev: PointerEvent) => {
      if (ev.pointerId !== pid) return;
      if (!ids) {
        if (Math.abs(ev.clientX - fromX) < 6) return;
        ids = views.views.map((v) => v.id);
        chip.setPointerCapture(pid);
        moved.current = true;
      }
      const chips = [...(row.current?.querySelectorAll<HTMLElement>("[data-view]") ?? [])];
      const target = chips.find((c) => {
        const r = c.getBoundingClientRect();
        return ev.clientX >= r.left && ev.clientX <= r.right;
      });
      const to = target?.dataset.view;
      if (!to || to === id) return;
      const next = ids.filter((x) => x !== id);
      next.splice(ids.indexOf(to), 0, id);
      ids = next;
      setDrag({ id, ids: next });
    };
    const up = () => {
      window.removeEventListener("pointermove", over);
      window.removeEventListener("pointerup", up);
      window.removeEventListener("pointercancel", up);
      if (ids && ids.join() !== views.views.map((v) => v.id).join()) saved.order(ids);
      setDrag(null);
      setTimeout(() => (moved.current = false), 0);
    };
    window.addEventListener("pointermove", over);
    window.addEventListener("pointerup", up);
    window.addEventListener("pointercancel", up);
  };

  const form = naming && (
    <NameForm
      views={views}
      naming={naming}
      now={now}
      onCancel={() => setNaming(null)}
      onDone={(name, fail) => (naming.kind === "rename" ? saved.rename(naming.view.id, name, fail) : saved.save(name, now, fail))}
    />
  );

  return (
    <div ref={row} className="sv" role="toolbar" aria-label={t("Saved views")} data-phone={phone || undefined}>
      <div className="sv-chips" role="radiogroup" aria-label={t("Saved views")}>
        <button type="button" role="radio" className="sv-chip" aria-checked={!active} onClick={() => onApply(null)}>
          {views.all_label}
          <small>{total}</small>
        </button>
        {list.map((v) => (
          <span key={v.id} className="sv-chip-wrap" data-view={v.id} data-dragging={drag?.id === v.id || undefined}>
            <button
              type="button"
              role="radio"
              className="sv-chip"
              aria-checked={v.id === active}
              onPointerDown={(e) => press(v.id, e)}
              onClick={() => {
                if (moved.current) return;
                onApply(v);
              }}
            >
              {v.name}
              {v.id === active && changed && <b className="sv-dot" role="img" aria-label={t("changed")} />}
              <small>{counts.get(v.id) ?? 0}</small>
            </button>
            {v.id === active && (
              <button
                ref={more}
                type="button"
                className="sv-more"
                aria-label={t("More for {}", v.name)}
                aria-haspopup="menu"
                aria-expanded={menu}
                onClick={(e) => {
                  at(e.currentTarget.parentElement);
                  setNaming(null);
                  setMenu((m) => !m);
                }}
              >
                <Icon name="dots-three" size={16} />
              </button>
            )}
          </span>
        ))}
      </div>
      {chosen && changed ? (
        <span className="sv-acts">
          <Button variant="ghost" size="sm" onClick={() => saved.update(chosen.id, now)}>
            {chosen.update_label}
          </Button>
          {!full && (
            <Button variant="ghost" size="sm" onClick={(e) => open({ kind: "save" }, e.currentTarget)}>
              {views.save_new_label}
            </Button>
          )}
        </span>
      ) : (
        differs &&
        !full && (
          <Button variant="ghost" size="sm" icon="plus" onClick={(e) => open({ kind: "save" }, e.currentTarget)}>
            {views.save_label}
          </Button>
        )
      )}
      {menu && chosen && (
        <Pop align={anchor} ignore={more} onClose={() => setMenu(false)} onEscape={() => more.current?.focus()}>
          <div role="menu" className="sv-menu" aria-label={chosen.name} ref={focusMenu} onKeyDown={menuKey}>
            <button type="button" role="menuitem" onClick={(e) => open({ kind: "rename", view: chosen }, e.currentTarget.closest(".sv-pop"))}>
              {views.rename_label}
            </button>
            <button type="button" role="menuitem" disabled={views.views[0]?.id === chosen.id} onClick={() => move(chosen.id, -1)}>
              {t("Move left")}
            </button>
            <button type="button" role="menuitem" disabled={views.views[views.views.length - 1]?.id === chosen.id} onClick={() => move(chosen.id, 1)}>
              {t("Move right")}
            </button>
            <button
              type="button"
              role="menuitem"
              className="sv-delete"
              onClick={() => {
                setMenu(false);
                saved.remove(chosen.id);
              }}
            >
              {views.delete_label}
            </button>
          </div>
        </Pop>
      )}
      {naming &&
        (phone ? (
          <Dialog title={naming.kind === "rename" ? views.rename_label : views.save_label} onClose={() => setNaming(null)}>
            {form}
          </Dialog>
        ) : (
          <Pop align={anchor} onClose={() => setNaming(null)} onEscape={backToOpener}>
            {form}
          </Pop>
        ))}
    </div>
  );
}

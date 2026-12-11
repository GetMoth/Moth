import { useCallback, useEffect, useRef, useState } from "react";
import { useApi } from "../api";
import type { ComingUpView } from "../bindings/ComingUpView";
import type { RadarItem } from "../bindings/RadarItem";
import { Button } from "../components/Button";
import { Dialog } from "../components/Dialog";
import { DialogError } from "../components/DialogError";
import { useToast } from "../components/toast-context";
import { RadarRow } from "../screens/tonight/Radar";
import { Deferred } from "../shell/Deferred";
import { useShell } from "../shell/context";
import { lazyNamed, openWhenLoaded } from "../shell/lazyLoad";
import { useOverlays } from "../shell/overlayContext";
import { messageOf, useUndoable } from "../shell/useUndoable";
import { t } from "../i18n/t";

const GoalPicker = lazyNamed(() => import("../screens/tonight/GoalPicker"), "GoalPicker");

type FilterKey = "all" | "wishlist" | "dlc";

const keep = (key: FilterKey, item: RadarItem): boolean => key === "all" || (key === "dlc") === (item.dlc_of !== null);

/** "See all" on the Wishlist panel: every wishlisted game and DLC by release date, what is out and what is coming. All words come from Rust. */
export function ComingUpDialog({ onClose }: { onClose: () => void }) {
  const api = useApi();
  const toast = useToast();
  const shell = useShell();
  const { ensureNotifications } = useOverlays();
  const [view, setView] = useState<ComingUpView | null>(null);
  const [filter, setFilter] = useState<FilterKey>("all");
  const [failed, setFailed] = useState<string | null>(null);
  const [picking, setPicking] = useState<RadarItem | null>(null);
  const undoable = useUndoable();
  const goal = (appid: string, item: RadarItem) => void undoable(() => api.setGoalBefore([appid], item.appid));

  const issued = useRef(0);
  const load = useCallback(() => {
    const id = ++issued.current;
    return api.getComingUp().then(
      (v) => {
        if (id !== issued.current) return;
        setFailed(null);
        setView(v);
      },
      (e) => {
        if (id === issued.current) setFailed(messageOf(e));
      },
    );
  }, [api]);
  useEffect(() => {
    void load();
  }, [load, shell.revision]);

  const open = (appid: string) => {
    onClose();
    shell.openGame(appid);
  };
  const act = async (item: RadarItem) => {
    try {
      if (item.dlc_of) return open(item.dlc_of.appid);
      if (item.out) {
        if (!item.in_up_next) await api.queueAdd(item.appid);
      } else {
        if (!item.alert) await ensureNotifications({ kind: "release", appid: item.appid });
        await api.setReleaseAlert(item.appid, !item.alert);
      }
      shell.bumpRevision();
    } catch (e) {
      toast(messageOf(e));
    }
  };

  return (
    <Dialog title={view?.title ?? t("Wishlist")} onClose={onClose} closeLabel={t("Close")} className="dg-coming">
      {failed && <DialogError message={failed} />}
      {view && (
        <>
          <p className="dg-coming-note">
            {view.note}
          </p>
          <div className="dg-coming-filters" role="group" aria-label={t("Show")}>
            {view.filters.map((f) => (
              <Button key={f.key} variant={filter === f.key ? "secondary" : "ghost"} aria-pressed={filter === f.key} disabled={!view.months.some((m) => m.items.some((i) => keep(f.key as FilterKey, i)))} onClick={() => setFilter(f.key as FilterKey)}>
                {f.label}
              </Button>
            ))}
          </div>
          {view.months.map((m) => {
            const items = m.items.filter((i) => keep(filter, i));
            if (items.length === 0) return null;
            return (
              <section key={m.label} className="dg-coming-month" aria-label={m.label}>
                <h3>
                  {m.label} <span>{items.length}</span>
                </h3>
                {items.map((item) => (
                  <RadarRow key={item.appid} item={item} onOpen={() => open(item.dlc_of?.appid ?? item.appid)} onAct={() => void act(item)} onGoal={item.out ? null : item.dlc_of ? () => goal(item.dlc_of!.appid, item) : () => openWhenLoaded([GoalPicker], () => setPicking(item))} />
                ))}
              </section>
            );
          })}
          {!view.months.some((m) => m.items.some((i) => keep(filter, i))) && <p className="dg-coming-note">{view.empty}</p>}
        </>
      )}
      {picking && (
        <Deferred>
          <GoalPicker item={picking} onClose={() => setPicking(null)} onPick={(appids) => void undoable(() => api.setGoalBefore(appids, picking.appid))} />
        </Deferred>
      )}
    </Dialog>
  );
}

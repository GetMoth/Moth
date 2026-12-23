import { useState } from "react";
import type { RadarItem } from "../../bindings/RadarItem";
import type { RadarView } from "../../bindings/RadarView";
import { Button } from "../../components/Button";
import { coverImage, useCoverUrlsVersion } from "../../components/coverImage";
import { glowStyle } from "../../components/glowStyle";
import { Icon } from "../../components/Icon";
import { usePanel } from "../../components/panelContext";
import { PanelBar, PanelHead, PanelList } from "../../components/PanelParts";
import { t } from "../../i18n/t";
import { Deferred } from "../../shell/Deferred";
import { useShell } from "../../shell/context";
import { lazyNamed, openWhenLoaded } from "../../shell/lazyLoad";
import { usePhone } from "../../shell/usePhonePlatform";
import { radarEmpty } from "./radarEmpty";
import { useStoreConnected } from "./useStoreConnected";
import { whenColour } from "./wishMath";

const GoalPicker = lazyNamed(() => import("./GoalPicker"), "GoalPicker");

/** Design mock: the Developer adds these to RadarItem / RadarView in Rust. `stores`: where it is wishlisted; `orders`: every item's appid in each sort, so collation stays in Rust. */
type WishItem = RadarItem & { stores?: string[]; year?: string; added_text?: string };
export type WishSort = "release" | "name" | "added";
type Orders = Partial<Record<WishSort, string[]>>;

function action(item: RadarItem): { icon: string; label: string } {
  if (item.out) return item.in_up_next ? { icon: "check", label: t("In queue") } : { icon: "plus", label: t("Add to queue") };
  return item.alert ? { icon: "bell-ringing", label: t("Alert on") } : { icon: "bell", label: t("Alert me") };
}

export function RadarRow({ item, onOpen, onAct, onGoal, added = false, fold }: { item: RadarItem; onOpen: () => void; onAct: () => void; onGoal: (() => void) | null; added?: boolean; fold?: { open: boolean; toggle: () => void } }) {
  useCoverUrlsVersion();
  const w = item as WishItem;
  const look = glowStyle(item.glow);
  const act = item.dlc_of ? { icon: "arrow-right", label: t("Open game") } : action(item);
  return (
    <div className="tn-radar-row" data-fold={fold ? (fold.open ? "open" : "closed") : undefined}>
      <button type="button" className="tn-radar-cover" aria-label={item.dlc_of ? t("{}, DLC for {}", item.name, item.dlc_of.name) : item.name} onClick={onOpen} style={{ boxShadow: look.ring }}>
        <span style={{ backgroundImage: coverImage(item.name, item.appid), filter: look.filter }} />
      </button>
      <span className="tn-radar-date">
        <span className="tn-radar-day">{item.day_of_month || "—"}</span>
        <span className="tn-radar-mon">{item.month}</span>
        {w.year ? <span className="tn-radar-year">{w.year}</span> : null}
      </span>
      <div className="tn-radar-text">
        {fold && (
          <button type="button" className="tn-radar-fold" aria-expanded={fold.open} aria-label={item.name} onClick={fold.toggle} />
        )}
        <span className="tn-radar-name">{item.name}</span>
        {item.dlc_of ? <span className="tn-radar-dlc">{t("DLC for {}", item.dlc_of.name)}</span> : null}
        <span className="tn-radar-when" style={{ color: whenColour(item) }} title={item.line}>
          {item.when}
        </span>
        {w.stores?.length || (added && w.added_text) ? <span className="tn-radar-stores">{[added ? w.added_text : null, ...(w.stores ?? [])].filter(Boolean).join(" · ")}</span> : null}
      </div>
      <Button variant="ghost" className="tn-radar-act" aria-pressed={item.out || item.dlc_of ? undefined : item.alert} onClick={onAct}>
        <Icon name={act.icon} size={16} />
        {act.label}
      </Button>
      {onGoal && (
        <Button variant="ghost" icon="flag-banner" className="tn-radar-act" onClick={onGoal}>
          {t("Set a goal")}
        </Button>
      )}
    </div>
  );
}

export type RadarProps = {
  radar: RadarView;
  onOpen: (appid: string) => void;
  onAdd: (item: RadarItem) => void;
  onAlert: (item: RadarItem) => void;
  onWishlist: () => void;
  onAll: () => void;
  /** Beat `appid` before `item` is out. */
  onGoal: (appids: string[], item: RadarItem) => void;
};

/** The wishlist by release date: what is out and what is coming. Prices live in their own panel. */
export function Radar({ radar, onOpen, onAdd, onAlert, onWishlist, onAll, onGoal }: RadarProps) {
  const shell = useShell();
  const phone = usePhone();
  const panel = usePanel("tn_radar", "m");
  const [picking, setPicking] = useState<string | null>(null);
  const [unfolded, setUnfolded] = useState<string | null>(null);
  const empty = radarEmpty(radar);
  const connected = useStoreConnected();
  const pickingItem = picking ? (radar.items.find((i) => i.appid === picking) ?? null) : null;
  const [sort, setSort] = useState<WishSort>("release");
  const order = (radar as RadarView & { orders?: Orders }).orders?.[sort];
  const rank = new Map(order?.map((id, i) => [id, i]));
  const items = order ? [...radar.items].sort((a, b) => (rank.get(a.appid) ?? 1e9) - (rank.get(b.appid) ?? 1e9)) : radar.items;
  const sorts: [WishSort, string][] = [
    ["release", t("Release date")],
    ["name", t("A to Z")],
    ["added", t("Date added")],
  ];
  return (
    <section aria-label={t("Wishlist")} className="tn-section pn tn-radar" {...panel?.props}>
      <PanelHead panel={panel} title={t("Wishlist")} />
      <PanelBar
        actions={
          <>
            <Button variant="ghost" onClick={onAll}>
              {t("See all upcoming")}
            </Button>
            <Button variant="ghost" onClick={onWishlist}>
              {t("Open wishlist")}
              <Icon name="arrow-right" />
            </Button>
          </>
        }
      >
        <span>{empty ? t("Nothing on your wishlist yet.") : radar.subtitle}</span>
      </PanelBar>
      {!empty && (
        <div className="tn-radar-sort" role="group" aria-label={t("Sort by")}>
          {sorts.map(([key, label]) => (
            <Button key={key} variant={sort === key ? "secondary" : "ghost"} aria-pressed={sort === key} onClick={() => setSort(key)}>
              {label}
            </Button>
          ))}
        </div>
      )}
      {empty ? (
        <div className="tn-wish-empty">
          <p>{t("Wishlist games on Steam, GOG or Epic and they show here with their release date.")}</p>
          {connected === false && (
            <Button variant="secondary" onClick={() => shell.go("settings", { tab: phone ? "devices" : "stores" })}>
              {phone ? t("Pair your computer") : t("Connect a store")}
            </Button>
          )}
        </div>
      ) : (
        <div className="tn-radar-list">
          {items.map((item) => {
            const goal = item.out ? null : item.dlc_of ? () => onGoal([item.dlc_of!.appid], item) : () => openWhenLoaded([GoalPicker], () => setPicking(item.appid));
            return <RadarRow key={item.appid} item={item} onOpen={() => onOpen(item.dlc_of?.appid ?? item.appid)} onAct={() => (item.dlc_of ? onOpen(item.dlc_of.appid) : item.out ? onAdd(item) : onAlert(item))} onGoal={goal} added={sort === "added"} fold={{ open: unfolded === item.appid, toggle: () => setUnfolded((u) => (u === item.appid ? null : item.appid)) }} />;
          })}
        </div>
      )}
      {pickingItem && (
        <Deferred>
          <GoalPicker item={pickingItem} onClose={() => setPicking(null)} onPick={(appids) => onGoal(appids, pickingItem)} />
        </Deferred>
      )}
      {!empty && <PanelList title={t("More on your wishlist")} max={panel?.more ? 6 : 2} rows={radar.more.map((m) => ({ key: m.appid, name: m.name, value: m.value, appid: m.appid, onOpen: () => onOpen(m.appid) }))} />}
    </section>
  );
}

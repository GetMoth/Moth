import { useState } from "react";
import type { RadarItem } from "../../bindings/RadarItem";
import type { RadarView } from "../../bindings/RadarView";
import { Button } from "../../components/Button";
import { coverImage } from "../../components/coverImage";
import { glowStyle } from "../../components/glowStyle";
import { Icon } from "../../components/Icon";
import { usePanel } from "../../components/panelContext";
import { PanelBar, PanelHead, PanelList } from "../../components/PanelParts";
import { t } from "../../i18n/t";
import { GoalPicker } from "./GoalPicker";

function whenColour(item: RadarItem): string {
  if (item.out) return "var(--k-c3aeff, #c3aeff)";
  return item.days_until <= 30 ? "var(--color-accent-2-200)" : "var(--color-neutral-400)";
}

function action(item: RadarItem): { icon: string; label: string } {
  if (item.out) return item.in_up_next ? { icon: "check", label: t("In Up next") } : { icon: "plus", label: t("Add to Up next") };
  return item.alert ? { icon: "bell-ringing", label: t("Alert on") } : { icon: "bell", label: t("Alert me") };
}

export function RadarRow({ item, onOpen, onAct, onGoal }: { item: RadarItem; onOpen: () => void; onAct: () => void; onGoal: (() => void) | null }) {
  const look = glowStyle(item.glow);
  const act = item.dlc_of ? { icon: "arrow-right", label: t("Open game") } : action(item);
  return (
    <div className="tn-radar-row">
      <button type="button" className="tn-radar-cover" aria-label={item.dlc_of ? t("{}, DLC for {}", item.name, item.dlc_of.name) : item.name} onClick={onOpen} style={{ boxShadow: look.ring }}>
        <span style={{ backgroundImage: coverImage(item.name, item.appid), filter: look.filter }} />
      </button>
      <span className="tn-radar-date">
        <span className="tn-radar-day">{item.day_of_month || "—"}</span>
        <span className="tn-radar-mon">{item.month}</span>
      </span>
      <div className="tn-radar-text">
        <span className="tn-radar-name">{item.name}</span>
        {item.dlc_of ? <span className="tn-radar-dlc">{t("DLC for {}", item.dlc_of.name)}</span> : null}
        <span className="tn-radar-when" style={{ color: whenColour(item) }} title={item.line}>
          {item.when}
        </span>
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
  onGoal: (appid: string, item: RadarItem) => void;
};

export function Radar({ radar, onOpen, onAdd, onAlert, onWishlist, onAll, onGoal }: RadarProps) {
  const panel = usePanel("tn_radar", "m");
  const [picking, setPicking] = useState<string | null>(null);
  const pickingItem = picking ? (radar.items.find((i) => i.appid === picking) ?? null) : null;
  return (
    <section aria-label={t("Release radar")} className="tn-section pn tn-radar" {...panel?.props}>
      <PanelHead panel={panel} title={t("Release radar")} />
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
        <span>{radar.subtitle}</span>
      </PanelBar>
      <div className="tn-radar-list">
        {radar.items.map((item) => {
          const goal = item.out ? null : item.dlc_of ? () => onGoal(item.dlc_of!.appid, item) : () => setPicking(item.appid);
          return <RadarRow key={item.appid} item={item} onOpen={() => onOpen(item.dlc_of?.appid ?? item.appid)} onAct={() => (item.dlc_of ? onOpen(item.dlc_of.appid) : item.out ? onAdd(item) : onAlert(item))} onGoal={goal} />;
        })}
      </div>
      {pickingItem && <GoalPicker item={pickingItem} onClose={() => setPicking(null)} onPick={(appid) => onGoal(appid, pickingItem)} />}
      <PanelList title={t("More on your wishlist")} max={panel?.more ? 6 : 2} rows={radar.more.map((m) => ({ key: m.appid, name: m.name, value: m.value, appid: m.appid, onOpen: () => onOpen(m.appid) }))} />
    </section>
  );
}

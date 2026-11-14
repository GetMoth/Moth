import { useState } from "react";
import type { ChoiceFacet } from "../../bindings/ChoiceFacet";
import type { BulkAction } from "../../bindings/BulkAction";
import { BulkBar } from "../../components/BulkBar";
import { Button } from "../../components/Button";
import { FinishedWhenDialog } from "../../dialogs/FinishedWhenDialog";
import { useDisplay } from "../../shell/display";
import { PopMenu, type PopItem } from "../card/PopMenu";
import { statusRows, statusChoices } from "../card/statusRows";
import { quickStatusOptions } from "./quickStatusOptions";
import { TvShelfPicker } from "./TvShelfPicker";
import { t, tp } from "../../i18n/t";

export type LibraryBulkBarProps = {
  count: number;
  shelves: ReadonlyArray<ChoiceFacet>;
  /** The Not games filter is open: the way out is "This is a game". */
  notGames: boolean;
  onClear: () => void;
  onAction: (action: BulkAction) => void;
};

function statusItems(ask: (on: boolean) => void, onAction: (action: BulkAction) => void): PopItem[] {
  return statusChoices(quickStatusOptions(), "wishlist").map((o) => {
    const row = statusRows()[o.status];
    const kind = o.status as "playing" | "never" | "endless" | "aside" | "dropped";
    return { id: o.status, label: o.label, icon: row?.icon, iconFill: row?.fill, tone: row?.tone, run: () => (o.status === "finished" ? ask(true) : onAction({ kind })) };
  });
}

export function LibraryBulkBar({ count, shelves, notGames, onClear, onAction }: LibraryBulkBarProps) {
  const [asking, setAsking] = useState(false);
  const [picking, setPicking] = useState(false);
  const { tv } = useDisplay();
  return (
    <BulkBar count={count} onClear={onClear}>
      {asking && (
        <FinishedWhenDialog
          subject={tp(count, "{} game", "{} games")}
          onClose={() => setAsking(false)}
          onChoose={(beforeMoth) => {
            setAsking(false);
            onAction({ kind: beforeMoth ? "finished_before_moth" : "finished" });
          }}
        />
      )}
      <Button variant="primary" size="sm" onClick={() => onAction({ kind: "up_next" })}>
        {t("Add to Up next")}
      </Button>
      <Button size="sm" onClick={() => setAsking(true)}>
        {t("Mark finished")}
      </Button>
      <Button size="sm" onClick={() => onAction({ kind: "aside" })}>
        {t("Set aside")}
      </Button>
      <PopMenu
        label={t("Set status")}
        items={statusItems(setAsking, onAction)}
        width={220}
        trigger={(p) => (
          <Button size="sm" icon="caret-down" {...p}>
            {t("Set status")}
          </Button>
        )}
      />
      <Button size="sm" onClick={() => onAction({ kind: notGames ? "is_game" : "not_game" })}>
        {notGames ? t("This is a game") : t("Not a game")}
      </Button>
      {tv ? (
        <Button size="sm" icon="caret-right" onClick={() => setPicking(true)}>
          {t("Add to shelf")}
        </Button>
      ) : (
        <select
          className="input"
          aria-label={t("Add to shelf")}
          value=""
          onChange={(e) => e.target.value && onAction({ kind: "shelf", name: e.target.value })}
        >
          <option value="">{t("Add to shelf…")}</option>
          {shelves.map((s) => (
            <option key={s.value} value={s.value}>
              {s.label}
            </option>
          ))}
        </select>
      )}
      {picking && (
        <TvShelfPicker
          shelves={shelves}
          onClose={() => setPicking(false)}
          onPick={(name) => {
            setPicking(false);
            onAction({ kind: "shelf", name });
          }}
        />
      )}
    </BulkBar>
  );
}

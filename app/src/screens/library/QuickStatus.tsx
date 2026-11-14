import { useState, type ReactNode } from "react";
import type { LibraryTile } from "../../bindings/LibraryTile";
import type { Status } from "../../bindings/Status";
import { useApi } from "../../api";
import { FinishedWhenDialog } from "../../dialogs/FinishedWhenDialog";
import { useUndoable } from "../../shell/useUndoable";
import { PopMenu, type PopItem } from "../card/PopMenu";
import { statusRows, statusChoices } from "../card/statusRows";
import { quickStatusOptions } from "./quickStatusOptions";
import { StatusDot } from "./StatusDot";
import { dotKind } from "./tileDot";
import { t } from "../../i18n/t";


/** Wishlist games, not-games and hidden games have no status to pick. */
const hasQuickStatus = (tile: LibraryTile) => !tile.wishlist && !tile.not_game && !tile.hidden && tile.status !== "wishlist";

/**
 * A tile's or row's status mark as a button: two clicks (open, pick) change the status without opening the card. The rows are the
 * card's own; Finished still asks "When did you finish?".
 */
export function QuickStatus({ tile, children }: { tile: LibraryTile; children?: ReactNode }) {
  const api = useApi();
  const undoable = useUndoable();
  const [asking, setAsking] = useState(false);
  const mark = (
    <>
      <StatusDot kind={dotKind(tile)} label={children ? undefined : tile.badge_label} />
      {children}
    </>
  );
  if (!hasQuickStatus(tile)) return <span className="lb-qs" data-static="">{mark}</span>;
  const apply = (status: Status, beforeMoth?: boolean) => void undoable(() => api.setGameStatus(tile.appid, status, beforeMoth));
  const items: PopItem[] = statusChoices(quickStatusOptions(), tile.status).map((o) => {
    const row = statusRows()[o.status];
    return { id: o.status, label: o.label, icon: row?.icon, iconFill: row?.fill, tone: row?.tone, selected: o.status === tile.status, run: () => o.status !== tile.status && (o.status === "finished" ? setAsking(true) : apply(o.status)) };
  });
  return (
    <>
      <PopMenu
        label={t("Status of {}", tile.name)}
        items={items}
        width={220}
        trigger={(p) => (
          <button type="button" className="lb-qs" aria-label={t("{}: {}. Change status", tile.name, tile.status_label)} title={t("Change status")} {...p}>
            {mark}
          </button>
        )}
      />
      {asking && (
        <FinishedWhenDialog
          subject={tile.name}
          onClose={() => setAsking(false)}
          onChoose={(beforeMoth) => {
            setAsking(false);
            apply("finished", beforeMoth);
          }}
        />
      )}
    </>
  );
}

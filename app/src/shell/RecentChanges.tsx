import { useState } from "react";
import { useApi } from "../api";
import { messageOf } from "../api/errors";
import { Button } from "../components/Button";
import { useToast } from "../components/toast-context";
import { useShell } from "./context";
import { useNow } from "./useNow";
import { forgetChange, useRecentChanges, type RecentChange } from "./recentChangesState";
import { t, tp } from "../i18n/t";

function ago(at: number, now: number): string {
  const min = Math.floor((now - at) / 60_000);
  if (min < 1) return t("Just now");
  if (min < 60) return tp(min, "{} min ago", "{} min ago");
  const hours = Math.floor(min / 60);
  return tp(hours, "{}h ago", "{}h ago");
}

/** The last five changes that came with Undo, under Notifications: what changed, when, and Undo. Undoing one takes back that change only. */
export function RecentChanges() {
  const changes = useRecentChanges();
  return changes.length > 0 ? <RecentList changes={changes} /> : null;
}

function RecentList({ changes }: { changes: ReadonlyArray<RecentChange> }) {
  const api = useApi();
  const toast = useToast();
  const { bumpRevision } = useShell();
  const now = useNow(true, 30_000);
  const [busy, setBusy] = useState<number | null>(null);
  const undo = async (c: RecentChange) => {
    setBusy(c.id);
    try {
      for (const token of c.tokens) await api.undo(token);
      toast(t("Undone: {}", c.text));
    } catch (e) {
      toast(messageOf(e));
    } finally {
      forgetChange(c.id);
      setBusy(null);
      bumpRevision();
    }
  };
  return (
    <section className="m-inbox-recent" aria-label={t("Recent changes")}>
      <div className="m-inbox-head">
        <span>{t("Recent changes")}</span>
      </div>
      {changes.map((c) => (
        <div key={c.id} className="m-inbox-item">
          <div className="m-inbox-text">
            <span className="m-inbox-title">{c.text}</span>
            <span className="m-inbox-sub">{ago(c.at, now)}</span>
          </div>
          <div className="m-inbox-actions">
            <Button size="sm" variant="secondary" icon="arrow-counter-clockwise" disabled={busy !== null} aria-label={t("Undo: {}", c.text)} onClick={() => void undo(c)}>
              {t("Undo")}
            </Button>
          </div>
        </div>
      ))}
    </section>
  );
}

import { useEffect, useState } from "react";
import { useApi } from "../api";
import type { NoLengthGame } from "../bindings/NoLengthGame";
import { Button } from "../components/Button";
import { Dialog } from "../components/Dialog";
import { Icon } from "../components/Icon";
import { Input } from "../components/Input";
import { useToast } from "../components/toast-context";
import { t, tp } from "../i18n/t";
import { useShell } from "../shell/context";
import { messageOf } from "../shell/useUndoable";
import { MAX_FILL_HOURS, parseHours } from "./fillHoursParse";

type Typed = { game: NoLengthGame; text: string; hours: number | null };

const typedOf = (games: NoLengthGame[], drafts: Record<string, string>): Typed[] =>
  games.map((game) => {
    const text = drafts[game.appid] ?? "";
    const hours = parseHours(text);
    return { game, text, hours: hours !== null && hours > 0 && hours <= MAX_FILL_HOURS ? hours : null };
  });

/** "Type game lengths": the queued games with no length (Plan's `no_length_games`), one hours box each. Saves each typed main story time the way the card does (`setMainTime`); no length is ever guessed. */
export function TypeLengthsDialog({ onClose }: { onClose: () => void }) {
  const api = useApi();
  const toast = useToast();
  const { bumpRevision } = useShell();
  const [games, setGames] = useState<NoLengthGame[] | null>(null);
  const [drafts, setDrafts] = useState<Record<string, string>>({});
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let live = true;
    api.getTonightView().then(
      (v) => live && setGames(v.plan.no_length_games),
      (e: unknown) => live && setError(messageOf(e)),
    );
    return () => {
      live = false;
    };
  }, [api]);

  const rows = typedOf(games ?? [], drafts);
  const ready = rows.filter((r) => r.hours !== null);
  const wrong = rows.some((r) => r.text.trim() !== "" && r.hours === null);

  const save = async () => {
    setBusy(true);
    setError(null);
    try {
      for (const r of ready) await api.setMainTime(r.game.appid, r.hours!);
      toast(tp(ready.length, "Saved {} length", "Saved {} lengths"));
      bumpRevision();
      onClose();
    } catch (e) {
      setError(messageOf(e));
      bumpRevision();
      setBusy(false);
    }
  };

  return (
    <Dialog title={t("Type game lengths")} closeLabel={t("Close")} onClose={onClose} className="st-steam ln-dialog">
      <form
        className="st-steam-form"
        onSubmit={(e) => {
          e.preventDefault();
          if (ready.length > 0 && !wrong) void save();
        }}
      >
        <p>{t("Main story hours for the games in your queue with no length. They go on the timeline as soon as you save.")}</p>
        {games && games.length === 0 && <p className="st-note">{t("Every game in your queue has a length.")}</p>}
        {games && games.length > 0 && (
          <ul className="ln-games" data-testid="type-lengths">
            {rows.map((r) => (
              <li key={r.game.appid} className="ln-game">
                <span className="ln-game-text">
                  <span className="ln-game-name">{r.game.name}</span>
                  <span className="ln-game-sub">{r.game.sub}</span>
                </span>
                <span className="ln-game-box">
                  <Input
                    aria-label={t("{}, main story hours", r.game.name)}
                    inputMode="decimal"
                    autoComplete="off"
                    aria-invalid={(r.text.trim() !== "" && r.hours === null) || undefined}
                    value={r.text}
                    onChange={(e) => setDrafts((d) => ({ ...d, [r.game.appid]: e.target.value }))}
                  />
                  <span className="ln-game-unit" aria-hidden="true">
                    {t("h")}
                  </span>
                </span>
              </li>
            ))}
          </ul>
        )}
        {wrong && (
          <p className="dg-error" role="alert">
            {t("That isn't a number of hours. Try 7.5 or 7,5.")}
          </p>
        )}
        <p className="st-note">{t("Not sure? HowLongToBeat lists main story times. A rough number is fine; you can change it on the game's card.")}</p>
        {error && (
          <span role="alert" className="au-error">
            <Icon name="warning-circle" />
            {error}
          </span>
        )}
        <div className="dialog-actions">
          <Button variant="ghost" onClick={onClose}>
            {t("Cancel")}
          </Button>
          <Button variant="primary" type="submit" disabled={busy || ready.length === 0 || wrong}>
            {tp(ready.length, "Save {} length", "Save {} lengths")}
          </Button>
        </div>
      </form>
    </Dialog>
  );
}

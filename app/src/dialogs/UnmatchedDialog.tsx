import { useEffect, useRef, useState } from "react";
import { useApi } from "../api";
import type { UnmatchedGame } from "../bindings/UnmatchedGame";
import type { UnmatchedPicker } from "../bindings/UnmatchedPicker";
import { Button } from "../components/Button";
import { Dialog } from "../components/Dialog";
import { PlainInput } from "../components/Input";
import { useToast } from "../components/toast-context";
import { useShell } from "../shell/context";
import { useDebouncedValue } from "../shell/useDebouncedValue";
import { useSingleFlight } from "../shell/useSingleFlight";
import { t } from "../i18n/t";
import { messageOf, useUndoable } from "../shell/useUndoable";

function usePicker(id: string, query: string | null): UnmatchedPicker | null {
  const api = useApi();
  const toast = useToast();
  const [picker, setPicker] = useState<UnmatchedPicker | null>(null);
  const issued = useRef(0);
  useEffect(() => {
    if (query === null) return;
    const n = ++issued.current;
    api.getUnmatchedCandidates(id, query).then(
      (p) => n === issued.current && setPicker(p),
      (e: unknown) => n === issued.current && toast(messageOf(e)),
    );
  }, [api, toast, id, query]);
  return picker;
}

/** Which game is this program: a search over the user's games, or the typed name as a new one. */
export function UnmatchedDialog({ id, onClose }: { id: string; onClose: () => void }) {
  const api = useApi();
  const undoable = useUndoable();
  const toast = useToast();
  const { bumpRevision } = useShell();
  const [typed, setTyped] = useState<string | null>(null);
  const picker = usePicker(id, useDebouncedValue(typed, 150));
  const current = picker !== null && picker.query === typed;
  const mounted = useRef(true);
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);
  const close = () => {
    if (mounted.current) onClose();
  };

  useEffect(() => {
    let live = true;
    api.getUnmatched().then(
      (v) => live && setTyped(v.items.find((i) => i.id === id)?.name ?? ""),
      () => live && setTyped(""),
    );
    return () => {
      live = false;
    };
  }, [api, id]);

  const { busy, once } = useSingleFlight();
  const answer = (game: UnmatchedGame) =>
    once(async () => {
      const done = await undoable(() => api.resolveUnmatched(id, game), undefined, (message) => {
        toast(message);
        bumpRevision();
        void api.getUnmatched().then(
          (v) => v.items.some((i) => i.id === id) || close(),
          () => undefined,
        );
      });
      if (done) close();
    });

  return (
    <Dialog
      title={picker?.title ?? t("Which game is this?")}
      onClose={onClose}
      actions={
        <>
          <Button variant="ghost" onClick={onClose}>{t("Cancel")}</Button>
          {current && picker.new_game_name && picker.new_game_label && (
            <Button variant="primary" disabled={busy} onClick={() => void answer({ kind: "new_game", name: picker.new_game_name ?? "" })}>{picker.new_game_label}</Button>
          )}
        </>
      }
    >
      <div className="dg-stack">
        {picker && <span>{picker.body}</span>}
        <PlainInput
          className="input"
          autoFocus
          aria-label={t("Search your games")}
          placeholder={picker?.placeholder ?? t("Search your games")}
          value={typed ?? ""}
          onChange={(e) => setTyped(e.target.value)}
        />
        {picker?.hits.map((h) => (
          <Button key={h.appid} variant="secondary" className="dg-hit" disabled={busy} onClick={() => void answer({ kind: "existing_game", appid: h.appid })}>
            {h.note ? t("{} · {}", h.name, h.note) : h.name}
          </Button>
        ))}
      </div>
    </Dialog>
  );
}

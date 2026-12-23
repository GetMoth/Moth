import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { useApi } from "../../api";
import type { ComingBackKey } from "../../bindings/ComingBackKey";
import type { ComingBackView } from "../../bindings/ComingBackView";
import type { SwapCandidate } from "../../bindings/SwapCandidate";
import { Button } from "../../components/Button";
import { coverImage, useCoverUrlsVersion } from "../../components/coverImage";
import { CoverArt } from "../../components/CoverArt";
import { useFocusTrap } from "../../components/useFocusTrap";
import { useToast } from "../../components/toast-context";
import { FinishedWhenDialog } from "../../dialogs/FinishedWhenDialog";
import { ListChoice } from "../../pad/ListChoice";
import { LAYER_RANK } from "../../pad/promptRegistry";
import { promptsFor } from "../../pad/prompts";
import { usePadAction } from "../../pad/usePadAction";
import { usePrompts } from "../../pad/usePrompts";
import { useLayer, useShell } from "../../shell/context";
import { messageOf, useUndoable } from "../../shell/useUndoable";
import { useSingleFlight } from "../../shell/useSingleFlight";
import "../../styles/tv-comingback.css";
import { useComingBack } from "./useComingBack";
import { t } from "../../i18n/t";

const ICONS: Record<ComingBackKey, string> = { keep: "queue", add: "queue", finish: "flag-checkered", swap: "arrows-left-right" };

/** Frame 1s: one obvious next action after a game. Rationale in app/README.md, "Coming back, disconnect, offline and Deck battery (step 7)". */
export function ComingBack({ view, onClose }: { view: ComingBackView; onClose: () => void }) {
  useCoverUrlsVersion();
  const api = useApi();
  const toast = useToast();
  const { go, keyCtx } = useShell();
  const undoable = useUndoable();
  const { once } = useSingleFlight();
  const root = useRef<HTMLDivElement>(null);
  const [asking, setAsking] = useState(false);
  const [candidates, setCandidates] = useState<SwapCandidate[] | null>(null);
  const finished = !view.actions.some((a) => a.key === "finish");

  const leave = () => {
    onClose();
    go("tonight");
  };
  useLayer("comingback", true, leave);
  useFocusTrap(root, leave);
  usePrompts("comingback", promptsFor("comingback", { finished }), LAYER_RANK);

  useEffect(() => {
    root.current?.querySelector<HTMLElement>(`[data-action="${view.focus}"]`)?.focus();
  }, [view]);

  usePadAction("pad-x", () => (keyCtx().topLayer === "comingback" && !finished ? (setAsking(true), true) : false), { overLayers: true });

  const finishWith = (beforeMoth: boolean) => {
    setAsking(false);
    void undoable(() => api.setGameStatus(view.appid, "finished", beforeMoth)).then((done) => done && leave());
  };

  const swap = () =>
    api.getSwapView().then(
      (v) => setCandidates(v.candidates.filter((c) => c.appid !== view.appid)),
      (e: unknown) => toast(messageOf(e)),
    );

  const run = (key: ComingBackKey) => {
    if (key === "finish") setAsking(true);
    else if (key === "swap") void swap();
    else if (key === "add") void once(() => undoable(() => api.queueAdd(view.appid))).then((done) => done && leave());
    else leave();
  };

  return createPortal(
    <div ref={root} className="cb-layer" role="dialog" aria-modal="true" aria-labelledby="cb-title" tabIndex={-1}>
      <div className="cb-art" style={{ backgroundImage: coverImage(view.name, view.appid) }} aria-hidden="true" />
      <div className="cb-body">
        <div className="cb-cover" aria-hidden="true">
          <CoverArt name={view.name} appid={view.appid} />
        </div>
        <div className="cb-text">
          <span className="cb-kicker">{t("Welcome back")}</span>
          <h2 id="cb-title" className="cb-title">
            {view.title}
          </h2>
          <p className="cb-sentence">{view.sentence}</p>
          <div className="cb-actions">
            {view.actions.map((a) => (
              <Button key={a.key} variant={a.primary ? "primary" : "secondary"} className="cb-action" icon={ICONS[a.key]} data-action={a.key} onClick={() => run(a.key)}>
                {a.label}
              </Button>
            ))}
          </div>
          <span className="cb-footer">{view.footer}</span>
        </div>
      </div>
      {asking && <FinishedWhenDialog subject={view.name} onClose={() => setAsking(false)} onChoose={finishWith} />}
      {candidates && (
        <ListChoice
          title={t("What were you playing instead of {}?", view.name.split(":")[0]?.trim() || view.name)}
          kicker={t("Not this game")}
          options={candidates.map((c) => ({ value: c.appid, label: c.name, hint: c.meta }))}
          value=""
          onClose={() => setCandidates(null)}
          onPick={(appid) => void undoable(() => api.editYearSession({ action: "move", id: view.session_id, appid })).then((done) => done && leave())}
        />
      )}
    </div>,
    document.body,
  );
}

export function ComingBackHost() {
  const { view, dismiss } = useComingBack();
  return view ? <ComingBack view={view} onClose={dismiss} /> : null;
}

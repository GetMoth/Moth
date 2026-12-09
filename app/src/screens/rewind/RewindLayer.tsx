import { useCallback, useEffect, useMemo, useRef } from "react";
import { t } from "../../i18n/t";
import type { RewindScope } from "../../bindings/RewindScope";
import type { RewindView } from "../../bindings/RewindView";
import { Button } from "../../components/Button";
import { Aurora, MothSwarm, Starfield } from "../../fx";
import { useThemeSpec } from "../../themes";
import { useLayer, useShell } from "../../shell/context";
import { useDisplay } from "../../shell/display";
import "../../styles/rewind.css";
import "../../styles/rewind-chrome.css";
import "../../styles/rewind-a.css";
import "../../styles/rewind-b.css";
import "../../styles/rewind-c.css";
import "../../styles/rewind-d.css";
import { REWIND_JUMP, type RewindAction } from "../../shell/keymap";
import { RewindActionsContext, type ListNav, type RewindActions } from "./actions";
import { Controls } from "./Controls";
import { enterSlide, inSlideControl } from "./slideFocus";
import { stopsAt } from "./player";
import { Slide } from "./Slide";
import { Stage } from "./Stage";
import { TopBar } from "./TopBar";
import { useRewindPlayer } from "./useRewindPlayer";
import { useRewindView } from "./useRewindView";

function Player({ view, onClose, onSupport }: { view: RewindView; onClose: () => void; onSupport: () => void }) {
  const { setController } = useShell().rewind;
  const { tv } = useDisplay();
  const { state, running, go, step, replay, toggle, hold, bindFill } = useRewindPlayer(view.chapters);
  const { current, epoch } = state;
  const { rewindFx } = useThemeSpec();
  const chapter = view.chapters[current];
  const last = current >= view.chapters.length - 1;

  const list = useRef<ListNav | null>(null);
  const registerList = useCallback((nav: ListNav | null) => {
    list.current = nav;
  }, []);

  const act = useCallback(
    (action: RewindAction) => {
      const move = (d: 1 | -1) => list.current?.move(d) ?? false;
      switch (action) {
        case "next": return step(1);
        case "prev": return step(-1);
        case "down": return void (move(1) || (tv && !inSlideControl(document) && enterSlide(document)) || step(1));
        case "up": return void (move(-1) || step(-1));
        case "pause": return toggle();
        case "jump-forward": return go(current + REWIND_JUMP);
        case "jump-back": return go(current - REWIND_JUMP);
        case "select": return list.current ? list.current.select() : step(1);
        case "back": return current === 0 ? onClose() : step(-1);
      }
    },
    [step, toggle, go, current, onClose, tv],
  );

  useEffect(() => {
    setController({ act });
    return () => setController(null);
  }, [setController, act]);

  const actions = useMemo<RewindActions>(() => ({ replay, next: () => step(1), support: onSupport, replayKey: epoch, registerList }), [replay, step, onSupport, epoch, registerList]);

  return (
    <RewindActionsContext.Provider value={actions}>
      {rewindFx === "frame" && (
        <span aria-hidden="true" className="rw-fx-frame">
          <MothSwarm pad={0} size={1.1} over pulse={epoch * 1000 + current} />
        </span>
      )}
      <TopBar title={view.title} chapters={view.chapters} current={current} epoch={epoch} stopped={stopsAt(chapter?.id)} bindFill={bindFill} onGo={go}>
        <Controls copy={view.copy} playing={running} first={current === 0} last={last} onToggle={toggle} onPrev={() => step(-1)} onNext={() => step(1)} onClose={onClose} />
      </TopBar>
      <Stage onPrev={() => step(-1)} onNext={() => step(1)} onHold={hold}>
        {chapter && <Slide key={`${epoch}:${chapter.id}`} view={view} chapter={chapter} />}
      </Stage>
    </RewindActionsContext.Provider>
  );
}

function Status({ error, onRetry, onClose }: { error: string | null; onRetry: () => void; onClose: () => void }) {
  return (
    <div className="rw-status" aria-busy={!error}>
      {error && (
        <div className="rw-status-body">
          <p role="alert">{t("Monthly recap couldn't load. {}", error)}</p>
          <Button variant="primary" onClick={onRetry}>{t("Try again")}</Button>
        </div>
      )}
      <Button variant="secondary" iconOnly icon="x" aria-label={t("Close recap")} className="rw-close" onClick={onClose} />
    </div>
  );
}

export function RewindLayer({ scope, onSupport }: { scope: RewindScope; onSupport: () => void }) {
  const { closeRewind } = useShell();
  const { view, error, retry } = useRewindView(scope);
  const frame = useRef<HTMLDivElement>(null);
  const { backdrop } = useThemeSpec();
  useLayer("rewind", true, closeRewind);
  useEffect(() => frame.current?.focus(), []);
  return (
    <div ref={frame} role="dialog" aria-modal="true" aria-label={t("Monthly recap")} tabIndex={-1} className="rw">
      {backdrop.kind === "stars" ? <Starfield colors={backdrop.colors} /> : backdrop.kind === "aurora" ? <Aurora /> : null}
      {view ? <Player view={view} onClose={closeRewind} onSupport={onSupport} /> : <Status error={error} onRetry={retry} onClose={closeRewind} />}
    </div>
  );
}

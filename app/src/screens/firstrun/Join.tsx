import { useCallback, useEffect, useRef, useState } from "react";
import { useApi } from "../../api";
import type { FirstRunCopy } from "../../bindings/FirstRunCopy";
import type { FirstRunView } from "../../bindings/FirstRunView";
import { brandColor } from "../../brand/brands";
import { Button } from "../../components/Button";
import { Cover } from "../../components/Cover";
import { Icon } from "../../components/Icon";
import { Dust } from "../../fx";
import { t } from "../../i18n/t";
import { LogoMark } from "../../shell/LogoMark";
import { messageOf } from "../../shell/useUndoable";
import { CountLine } from "../settings/CountParts";
import { Status } from "./phoneParts";
import { useScreenActions } from "./screenActions";
import "../../styles/firstrun-steam.css";
import "../../styles/firstrun-join.css";

const POLL_MS = 1500;
const START_MS = 700;
const RETRY_MS = 2000;
const TRIES = 3;
const SLOTS = 9;

const pause = (ms: number) => new Promise<void>((done) => setTimeout(done, ms));

type Run = { state: "running" | "clean" } | { state: "failed"; problem: string };

/**
 * The sync this screen answers for. The pass the pairing starts keeps its failures to itself, so this waits for any pass that
 * is running, runs its own, and tries again quietly because the other device may not be listening yet. Once the library is here,
 * a later background pass does not take the screen back to syncing.
 */
function useJoinSync() {
  const api = useApi();
  const [view, setView] = useState<FirstRunView | null>(null);
  const [run, setRun] = useState<Run>({ state: "running" });
  const current = useRef(0);

  const refresh = useCallback(
    (settled: boolean) => api.getFirstRunView().then((v) => setView((had) => (settled && had?.paired?.phase === "done" && v.paired?.phase !== "done" ? had : v)), () => undefined),
    [api],
  );

  const sync = useCallback(async () => {
    const mine = ++current.current;
    const live = () => current.current === mine;
    let problem: string | null = null;
    for (let i = 0; i < TRIES; i++) {
      await pause(i === 0 ? START_MS : RETRY_MS);
      while (live() && (await api.getSyncStatus().then((s) => s.status === "syncing", () => false))) await pause(POLL_MS);
      if (!live()) return;
      problem = await api.syncDevicesNow().then((r) => r.failures[0]?.text ?? r.problems[0] ?? null, messageOf);
      if (problem === null) break;
    }
    if (!live()) return;
    await refresh(false);
    if (live()) setRun(problem === null ? { state: "clean" } : { state: "failed", problem });
  }, [api, refresh]);

  useEffect(() => {
    void sync();
    return () => {
      current.current += 1;
    };
  }, [sync]);

  const clean = run.state === "clean";
  useEffect(() => {
    let reading = false;
    const read = () => {
      if (reading) return;
      reading = true;
      void refresh(clean).finally(() => {
        reading = false;
      });
    };
    read();
    const timer = window.setInterval(read, POLL_MS);
    return () => window.clearInterval(timer);
  }, [refresh, clean]);

  const again = () => {
    setRun({ state: "running" });
    void sync();
  };

  return { view, run, again };
}

export type JoinProps = { copy: FirstRunCopy; busy: boolean; onImport: () => void; onFinish: (countShown: boolean) => void };

/** "I already use Moth", once paired: the library coming over, then "Your library is here". Open Moth ends setup from every state. */
export function Join({ copy, busy, onImport, onFinish }: JoinProps) {
  const { view, run, again } = useJoinSync();
  const countShown = useRef(false);
  const primary = useRef<HTMLButtonElement>(null);
  const p = view?.paired ?? null;
  const games = p?.games ?? 0;
  const heard = p?.phase === "done";
  const state = run.state === "failed" ? "failed" : run.state === "running" || !p || p.phase === "syncing" ? "syncing" : !heard ? "waiting" : games === 0 ? "empty" : "done";

  const open = () => onFinish(countShown.current);
  const main = state === "failed" || state === "waiting" ? again : state === "empty" ? onImport : open;
  useScreenActions({ primary: main });
  useEffect(() => {
    if (!document.activeElement?.closest(".fr-count")) primary.current?.focus({ preventScroll: true });
  }, [state]);

  const syncingTitle = p ? (p.phase === "paired" && p.status) || t("Syncing with {}", p.device_name) : t("Syncing with your other device");
  const title = { syncing: syncingTitle, failed: t("Sync didn't finish"), waiting: t("Waiting for {}", p?.device_name ?? ""), empty: p?.title, done: p?.title }[state];
  const body = {
    syncing: t("Covers and play come in after the games. You can open Moth now, it keeps syncing."),
    failed: t("You can open Moth now. It keeps trying."),
    waiting: t("Make sure Moth is open on {}.", p?.device_name ?? ""),
    empty: t("{} has no games yet. Import yours here and they show up on both.", p?.device_name ?? ""),
    done: null,
  }[state];
  const covers = view?.lighting?.covers ?? [];
  const openMoth = t("Open Moth");

  return (
    <>
      <Dust n={46} />
      <div className="fr-col fj" data-state={state}>
        <div className="fr-text">
          <span className="fr-wordmark">
            <LogoMark size={30} />
            moth
          </span>
          <h1 className="fr-h1">{title}</h1>
          {body && <p className="fr-body fr-body-lg">{body}</p>}
        </div>
        <div className="fj-came">
          {p && games > 0 && (
            <div className="pf-figs" aria-live="polite">
              <div className="pf-fig" data-testid="join-games">
                <b>{p.games_text}</b>
                <small>{p.games_label}</small>
              </div>
              {state === "done" && (
                <div className="pf-fig">
                  <b>{p.hours_text}</b>
                  <small>{p.hours_label}</small>
                </div>
              )}
            </div>
          )}
          {state === "syncing" && (
            <div className="pf-progress" data-busy="" aria-hidden="true">
              <i />
            </div>
          )}
          {state === "failed" && run.state === "failed" && <Status icon="warning-circle">{run.problem}</Status>}
          {state === "done" && p && (
            <>
              {p.stores.length > 0 && (
                <div className="fr-meter pf-meter">
                  <span className="fr-meter-bar" aria-hidden="true">
                    {p.stores.map((s) => (
                      <i key={s.id} style={{ flexGrow: s.games, background: brandColor(s.id) }} />
                    ))}
                  </span>
                  <span className="fr-meter-legend">
                    {p.stores.map((s) => (
                      <span key={s.id}>
                        <b style={{ background: brandColor(s.id) }} />
                        {s.label}
                      </span>
                    ))}
                  </span>
                </div>
              )}
              <Status icon="check-circle" tone="ok">
                {p.status}
              </Status>
            </>
          )}
        </div>
        <CountLine onShown={() => (countShown.current = true)} />
        <div className="fr-actions fr-actions-start">
          {(state === "failed" || state === "waiting") && (
            <Button ref={primary} variant="primary" className="fr-primary" icon="arrows-clockwise" onClick={main}>
              {t("Try again")}
            </Button>
          )}
          {state === "empty" && (
            <Button ref={primary} variant="primary" className="fr-primary" onClick={main}>
              {copy.hello.primary}
              <Icon name="arrow-right" />
            </Button>
          )}
          {state === "syncing" || state === "done" ? (
            <Button ref={primary} variant="primary" className="fr-primary" disabled={busy} onClick={open}>
              {openMoth}
              <Icon name="arrow-right" />
            </Button>
          ) : (
            <Button variant="secondary" className="fj-second" disabled={busy} onClick={open}>
              {openMoth}
            </Button>
          )}
          {(state === "failed" || state === "waiting") && (
            <Button variant="ghost" className="fr-quiet" onClick={onImport}>
              {copy.hello.primary}
            </Button>
          )}
        </div>
      </div>
      <div className="fr-side">
        <div className="fr-halo" aria-hidden="true" />
        <div className="sl-shelf" aria-hidden="true">
          {Array.from({ length: SLOTS }, (_, i) => covers[i]).map((c, i) => (
            <span key={c?.appid ?? `empty-${i}`} className="sl-cv" style={{ animationDelay: `${i * 60}ms` }}>
              {c ? <Cover name={c.name} appid={c.appid} thumb={240} radius="var(--radius-control)" /> : <span className="sl-cv-empty" />}
            </span>
          ))}
        </div>
      </div>
    </>
  );
}

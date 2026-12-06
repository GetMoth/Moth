import { useCallback, useEffect, useRef, useState } from "react";
import { useApi } from "../../api";
import { brandColor } from "../../brand/brands";
import type { FirstRunCopy } from "../../bindings/FirstRunCopy";
import type { FirstRunView } from "../../bindings/FirstRunView";
import type { PairingView } from "../../bindings/PairingView";
import { Button } from "../../components/Button";
import { Cover } from "../../components/Cover";
import { Icon } from "../../components/Icon";
import { LogoMark } from "../../shell/LogoMark";
import { messageOf } from "../../shell/useUndoable";
import { DeviceCard, Qr } from "../pairing/PairParts";
import { PairFlow } from "../pairing/PairFlow";
import { Dots } from "./parts";
import { PhoneScreen, Status } from "./phoneParts";
import { useScreenActions } from "./screenActions";

const POLL_MS = 900;

type Sheet = { start: "choose" | "resume"; join?: "camera" | "typed" } | null;

/** Shows this phone's code inline and waits; once the other device answers, the pairing sheet takes over (`onHandOver`). */
function Waiting({ copy, onHandOver, onScan, onAlone }: { copy: FirstRunCopy; onHandOver: () => void; onScan: () => void; onAlone: () => void }) {
  const api = useApi();
  const c = copy.phone;
  const [view, setView] = useState<PairingView | null>(null);
  const [error, setError] = useState<string | null>(null);
  const handed = useRef(false);
  const ends = useRef({ onHandOver });
  useEffect(() => {
    ends.current = { onHandOver };
  });

  const take = useCallback((v: PairingView | null) => {
    if (!v || v.step === "showing" || v.step === "expired" || v.step === "choose") {
      setView(v);
      return;
    }
    handed.current = true;
    ends.current.onHandOver();
  }, []);

  useEffect(() => {
    let live = true;
    api.pairingOpen("show").then((v) => live && take(v), (e: unknown) => live && setError(messageOf(e)));
    const timer = window.setInterval(() => {
      api.pairingStatus().then((v) => live && !handed.current && take(v), () => {});
    }, POLL_MS);
    return () => {
      live = false;
      window.clearInterval(timer);
      if (!handed.current) void api.pairingAct("cancel").catch(() => {});
    };
  }, [api, take]);

  const fresh = () => api.pairingOpen("show").then(take, (e: unknown) => setError(messageOf(e)));
  /** The shown code is cancelled before the sheet opens its own session, so the cancel never lands on the new one. */
  const scanInstead = () => {
    handed.current = true;
    void api.pairingAct("cancel").then(onScan, onScan);
  };

  return (
    <PhoneScreen
      dots={<Dots copy={copy} step="sync" phone />}
      title={c.waiting_title}
      body={c.waiting_body}
      middle={
        <div className="pf-code" data-testid="sync-code">
          {view?.qr && <Qr text={view.qr} size={176} />}
          {view?.code && <code className="pair-code">{view.code}</code>}
          {view?.expires_line && (
            <span className="pair-expires" role="timer">
              {view.expires_line}
            </span>
          )}
          {view?.step === "expired" ? (
            <Button variant="secondary" onClick={() => void fresh()}>
              {view.primary}
            </Button>
          ) : (
            <Status icon="circle-notch" tone="busy">
              {c.waiting_status}
            </Status>
          )}
          {error && (
            <p className="pf-status" role="alert">
              <Icon name="warning-circle" />
              <span>{error}</span>
            </p>
          )}
        </div>
      }
      actions={
        <>
          <Button variant="secondary" icon="camera" onClick={scanInstead}>
            {c.scan_instead}
          </Button>
          <Button variant="ghost" className="fr-quiet" onClick={onAlone}>
            {c.alone}
          </Button>
        </>
      }
    />
  );
}

/** The games, hours and store breakdown that came over, and covers as they land. */
function Paired({ copy, view, onNext }: { copy: FirstRunCopy; view: FirstRunView; onNext: () => void }) {
  const p = view.paired;
  if (!p) return null;
  const c = copy.phone;
  const arriving = p.phase === "syncing";
  const done = p.phase === "done";
  const covers = (view.lighting?.covers ?? []).slice(0, 10);
  return (
    <PhoneScreen
      dots={<Dots copy={copy} step="sync" phone />}
      top={
        (arriving || done) && covers.length > 0 ? (
          <div className="pf-shelf" aria-hidden="true">
            {Array.from({ length: 10 }, (_, i) => covers[i]).map((cv, i) => (
              <span key={cv?.appid ?? `empty-${i}`} className="pf-cv" data-lit={cv ? "" : undefined}>
                {cv ? <Cover name={cv.name} appid={cv.appid} thumb={240} radius="var(--radius-control)" /> : <span className="pf-cv-empty" />}
              </span>
            ))}
          </div>
        ) : undefined
      }
      title={p.title}
      body={p.body ?? undefined}
      middle={
        <>
          {p.phase === "paired" && (
            <div className="pair pf-pair" data-layout="phone" data-step="connecting">
              <div className="pair-devices">
                <DeviceCard card={p.this_device} />
                <span className="pair-link" aria-hidden="true">
                  <Icon name="arrows-left-right" size={22} />
                </span>
                <DeviceCard card={p.other_device} />
              </div>
            </div>
          )}
          {(arriving || done) && (
            <div className="pf-figs" aria-live="polite">
              <div className="pf-fig" data-testid="sync-games">
                <b>{p.games_text}</b>
                <small>{p.games_label}</small>
              </div>
              {done && (
                <div className="pf-fig">
                  <b>{p.hours_text}</b>
                  <small>{p.hours_label}</small>
                </div>
              )}
            </div>
          )}
          {arriving && <div className="pf-progress" data-busy="" aria-hidden="true"><i /></div>}
          {done && p.stores.length > 0 && (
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
          {p.status && (
            <Status icon={done ? "check-circle" : "circle-notch"} tone={done ? "ok" : "busy"}>
              {p.status}
            </Status>
          )}
        </>
      }
      primary={{ label: c.continue_label, onClick: onNext }}
    />
  );
}

export type SyncProps = { copy: FirstRunCopy; view: FirstRunView; onNext: () => void; onPaired: () => void };

/** Phone step 1: pair with Moth on another device (scan, type or show a code), or go on alone. Once paired it shows the sync coming in. */
export function Sync({ copy, view, onNext, onPaired }: SyncProps) {
  const c = copy.phone;
  const [mode, setMode] = useState<"start" | "waiting">("start");
  const [sheet, setSheet] = useState<Sheet>(null);
  const scan = () => setSheet({ start: "choose", join: "camera" });
  useScreenActions({ primary: view.paired ? onNext : scan, skip: onNext });

  const pairFlow = sheet && (
    <PairFlow
      start={sheet.start}
      join={sheet.join}
      onClose={() => {
        setSheet(null);
        setMode("start");
      }}
      onPaired={onPaired}
    />
  );

  if (view.paired) return (
    <>
      <Paired copy={copy} view={view} onNext={onNext} />
      {pairFlow}
    </>
  );

  if (mode === "waiting" && !sheet)
    return (
      <Waiting
        copy={copy}
        onHandOver={() => setSheet({ start: "resume" })}
        onScan={() => {
          setMode("start");
          scan();
        }}
        onAlone={onNext}
      />
    );

  const [before, place, after] = c.sync_note;
  return (
    <>
      <PhoneScreen
        dots={<Dots copy={copy} step="sync" phone />}
        top={
          <span className="fr-wordmark">
            <LogoMark size={26} />
            moth
          </span>
        }
        title={c.sync_title}
        body={c.sync_body}
        middle={
          <div className="pf-note">
            <Icon name="info" />
            <p>
              {before}
              {place !== undefined && <strong>{place}</strong>}
              {after}
            </p>
          </div>
        }
        primary={{ label: c.scan, icon: "camera", onClick: scan, focus: true }}
        actions={
          <>
            <div className="pf-two">
              <Button variant="secondary" icon="keyboard" onClick={() => setSheet({ start: "choose", join: "typed" })}>
                {c.enter}
              </Button>
              <Button variant="secondary" icon="qr-code" onClick={() => setMode("waiting")}>
                {c.show}
              </Button>
            </div>
            <Button variant="ghost" className="fr-quiet" onClick={onNext}>
              {c.alone}
            </Button>
          </>
        }
      />
      {pairFlow}
    </>
  );
}


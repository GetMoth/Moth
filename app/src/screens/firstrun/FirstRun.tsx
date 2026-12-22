import "../../styles/firstrun.css";
import "../../styles/firstrun-b.css";
import "../../styles/firstrun-c.css";
import "../../styles/firstrun-d.css";
import "../../styles/firstrun-e.css";
import "../../styles/firstrun-phone.css";
import { useEffect, useMemo, useRef, useState } from "react";
import { usePrompts } from "../../pad/usePrompts";
import { LAYER_RANK } from "../../pad/promptRegistry";
import { firstRunPrompts } from "../../pad/prompts";
import { Button } from "../../components/Button";
import { useShell } from "../../shell/context";
import type { FirstRunAction } from "../../shell/keymap";
import { Evenings } from "./Evenings";
import { FirstThree } from "./FirstThree";
import { Hello } from "./Hello";
import { Join } from "./Join";
import { Lighting } from "./Lighting";
import { NoStores } from "./NoStores";
import { PhoneGames } from "./PhoneGames";
import { Profile } from "./Profile";
import { Reveal } from "./Reveal";
import { LampContext, type LampState } from "./lampContext";
import { ScreenActionsContext, type ScreenActions, type ScreenActionsHost } from "./screenActions";
import { SteamLibrary } from "./SteamLibrary";
import { Stores } from "./Stores";
import { Sync } from "./Sync";
import { neighbour } from "./steps";
import { usePhone, useWindowNarrow } from "../../shell/usePhonePlatform";
import { useFirstRun } from "./useFirstRun";
import { t } from "../../i18n/t";

function Pending({ busy, onBack, onNext }: { busy: boolean; onBack: () => void; onNext: () => void }) {
  return (
    <div className="fr-col">
      <div className="fr-text">
        <p className="fr-body">{t("Loading…")}</p>
      </div>
      <div className="fr-actions">
        <Button variant="primary" className="fr-primary" disabled={busy} onClick={onNext}>
          {t("Continue")}
        </Button>
        <Button variant="ghost" className="fr-quiet" onClick={onBack}>
          {t("Back")}
        </Button>
      </div>
    </div>
  );
}

function LoadFailed({ message, onRetry, onSkip }: { message: string; onRetry: () => void; onSkip: () => void }) {
  return (
    <div className="fr-col" role="alert">
      <div className="fr-text">
        <p className="fr-body">{message}</p>
      </div>
      <div className="fr-actions">
        <Button variant="primary" className="fr-primary" onClick={onRetry}>
          {t("Retry")}
        </Button>
        <Button variant="ghost" className="fr-quiet" onClick={onSkip}>
          {t("Skip setup")}
        </Button>
      </div>
    </div>
  );
}

export type FirstRunProps = { onDone: () => void };

/** First run (v21 section 3), shown over the app while `first_run_due`: one step router, a dot row and the background import. */
export function FirstRun({ onDone }: FirstRunProps) {
  const narrow = useWindowNarrow();
  const phone = usePhone({ mobile: narrow });
  const f = useFirstRun(onDone, phone);
  const shell = useShell();
  const [joined, setJoined] = useState(false);
  const countShown = useRef(false);
  const onCountShown = () => {
    countShown.current = true;
  };
  const screenRef = useRef<ScreenActions | null>(null);
  const host = useMemo<ScreenActionsHost>(
    () => ({
      register: (actions) => {
        screenRef.current = actions;
        return () => {
          if (screenRef.current === actions) screenRef.current = null;
        };
      },
    }),
    [],
  );
  const { copy, step, view } = f;
  const lampState = useMemo<LampState>(() => ({ lamp: f.lamp, busy: f.importing, retry: f.retryImport }), [f.lamp, f.importing, f.retryImport]);
  const first = step === f.steps[0];
  const missing = !!view && ((step === "lighting" && !view.lighting) || (step === "reveal" && !view.reveal) || (step === "first_three" && !view.first_three) || (step === "starts_tonight" && !view.no_stores));
  const last = step ? neighbour(f.steps, step, 1) === null : false;

  const back = step && !first ? () => f.go(-1) : null;
  const joining = joined && step === "hello";
  const forward = (step === "hello" && !joining) || step === "stores" || step === "evenings" || step === "reveal" || (step === "lighting" && f.view?.lighting?.can_see) ? () => f.go(1) : null;
  const onProfile = joining || step === "profile" || step === "steam_library" || step === "sync" || step === "phone_games";
  usePrompts("firstrun", firstRunPrompts(step, { back: !!back, next: !!forward || onProfile }), shell.topLayer ? 0 : LAYER_RANK);
  const latest = useRef({ back, forward, onProfile });
  useEffect(() => {
    latest.current = { back, forward, onProfile };
  });
  const { setController } = shell.firstRun;
  useEffect(() => {
    const act = (action: FirstRunAction) => {
      if (document.querySelector(".dialog-backdrop")) return;
      const now = latest.current;
      if (action === "back") now.back?.();
      else if (action === "next") (now.onProfile ? screenRef.current?.primary : now.forward)?.();
      else if (action === "skip") screenRef.current?.skip?.();
      else if (action === "primary") (screenRef.current?.primary ?? now.forward)?.();
      else screenRef.current?.swap?.(document.activeElement);
    };
    setController({ act });
    return () => setController(null);
  }, [setController]);

  return (
    <ScreenActionsContext.Provider value={host}>
    <LampContext.Provider value={lampState}>
    <div role="dialog" aria-modal="true" aria-label={t("Set up Moth")} className="fr-root" data-step={step ?? undefined} data-case={view?.case}>
      {f.loadError && !view && <LoadFailed message={f.loadError} onRetry={f.retry} onSkip={() => void f.skip()} />}
      {copy && step === "hello" && !joining && <Hello copy={copy} paired={!!view?.paired} onNext={() => f.go(1)} onJoined={() => setJoined(true)} />}
      {copy && joining && <Join copy={copy} busy={f.busy} onImport={() => { setJoined(false); f.go(1); }} onFinish={(countShown) => void f.finishSynced(countShown)} />}
      {copy && view && step === "sync" && <Sync copy={copy} view={view} onNext={() => f.go(1)} onPaired={() => void f.reload()} />}
      {copy && step === "phone_games" && <PhoneGames copy={copy} onBack={() => f.go(-1)} onNext={() => f.go(1)} />}
      {copy && step === "profile" && <Profile copy={copy} phone={phone} paired={phone ? view?.paired : null} last={phone && last} onCountShown={onCountShown} onBack={() => f.go(-1)} onNext={phone && last ? () => void f.finishSynced(countShown.current) : () => f.go(1)} />}
      {copy && step === "steam_library" && <SteamLibrary copy={copy} privateCopy={view?.stores.steam_private ?? null} onBack={() => f.go(-1)} onNext={() => f.go(1)} onConnected={f.connected} />}
      {copy && view && step === "stores" && <Stores copy={copy} view={view} phone={phone} hidden={f.hidden} onHide={f.hide} onBack={() => f.go(-1)} onNext={() => f.go(1)} onConnected={f.connected} onChanged={f.reload} />}
      {copy && view && step === "evenings" && f.evenings && (
        <Evenings copy={copy} view={view} value={f.evenings} onChange={f.setEvenings} onBack={() => f.go(-1)} onNext={() => f.go(1)} onSkip={(answer) => f.go(1, answer)} />
      )}
      {copy && view && step === "lighting" && <Lighting copy={copy} view={view} onBack={() => f.go(-1)} onNext={() => f.go(1)} />}
      {copy && view && step === "reveal" && <Reveal copy={copy} view={view} onBack={() => f.go(-1)} onNext={() => f.go(1)} />}
      {copy && view && step === "first_three" && <FirstThree copy={copy} view={view} busy={f.busy} onCountShown={onCountShown} onBack={() => f.go(-1)} onFinish={(picks, start) => void f.finish(picks, start, undefined, countShown.current)} />}
      {copy && view && step === "starts_tonight" && <NoStores copy={copy} view={view} busy={f.busy} onStores={() => f.enter("stores")} onCountShown={onCountShown} onFinish={() => void f.finish([], false, undefined, countShown.current)} />}
      {copy && missing && <Pending busy={f.busy} onBack={() => f.go(-1)} onNext={() => (last ? void f.finish([], false) : f.go(1))} />}
    </div>
    </LampContext.Provider>
    </ScreenActionsContext.Provider>
  );
}

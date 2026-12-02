import { tp } from "../../i18n/t";
import { useCallback, useEffect, useRef, useState } from "react";
import { useApi } from "../../api";
import type { FirstRunCopy } from "../../bindings/FirstRunCopy";
import type { PhoneGamesView } from "../../bindings/PhoneGamesView";
import { Button } from "../../components/Button";
import { useToast } from "../../components/toast-context";
import { messageOf } from "../../shell/useUndoable";

type Stage = "why" | "waiting" | "denied" | "apps";

export type PhoneRecordingProps = { copy: FirstRunCopy; onDone: () => void };

/** Phone first run, v24 frames 8c-8f: ask for usage access, wait for the round trip to Settings, then tick which apps are games. */
export function PhoneRecording({ copy, onDone }: PhoneRecordingProps) {
  const api = useApi();
  const toast = useToast();
  const hello = copy.hello;
  const [stage, setStage] = useState<Stage>("why");
  const [view, setView] = useState<PhoneGamesView | null>(null);
  const [ticked, setTicked] = useState<Record<string, boolean>>({});
  const [busy, setBusy] = useState(false);
  const [note, setNote] = useState<string | null>(null);
  const done = useRef(onDone);
  useEffect(() => {
    done.current = onDone;
  });

  const showApps = useCallback((next: PhoneGamesView) => {
    setView(next);
    setTicked(Object.fromEntries(next.apps.filter((a) => a.game).map((a) => [a.package, true])));
    setStage("apps");
  }, []);

  useEffect(() => {
    let live = true;
    api.getPhoneGames().then(
      (next) => {
        if (!live) return;
        setView(next);
        if (!next.available) done.current();
        else if (next.usage_access) showApps(next);
      },
      (e: unknown) => {
        if (!live) return;
        toast(messageOf(e));
        done.current();
      },
    );
    return () => {
      live = false;
    };
  }, [api, showApps, toast]);

  useEffect(() => {
    if (stage !== "waiting") return;
    const back = () => {
      if (document.visibilityState !== "visible") return;
      api.getPhoneGames().then((next) => (next.usage_access ? showApps(next) : setStage("denied")), () => setStage("denied"));
    };
    document.addEventListener("visibilitychange", back);
    return () => document.removeEventListener("visibilitychange", back);
  }, [stage, api, showApps]);

  const openSettings = (next: Stage) => {
    setNote(null);
    api.openUsageSettings().then(
      () => setStage(next),
      (e) => setNote(messageOf(e)),
    );
  };

  const count = view ? view.apps.filter((a) => a.game && ticked[a.package]).length : 0;
  const shown = view ? view.apps.filter((a) => a.game) : [];

  const addOrFind = async (label: string): Promise<string | undefined> => {
    try {
      return (await api.addGame(label, null, "library")).card?.appid;
    } catch (e) {
      if (!/already in your library/i.test(messageOf(e))) throw e;
      const key = label.trim().toLowerCase();
      return (await api.getLibraryView()).tiles.find((t) => t.name.trim().toLowerCase() === key)?.appid;
    }
  };

  const confirm = async () => {
    if (!view) return;
    setBusy(true);
    setNote(null);
    try {
      for (const app of shown.filter((a) => ticked[a.package])) {
        const match = view.suggestions.find((s) => s.package === app.package);
        const appid = match?.appid ?? (await addOrFind(app.label));
        if (appid) await api.setPhoneGame(app.package, appid);
      }
      onDone();
    } catch (e) {
      setNote(messageOf(e));
      setBusy(false);
    }
  };

  if (stage === "apps") {
    const primary = count === 0 ? hello.rec_apps_primary_none : tp(count, "Count {} game", "Count {} games");
    return (
      <div className="fr-col">
        <div className="fr-text">
          <h1 className="fr-h1">{hello.rec_apps_title}</h1>
          <p className="fr-body">{shown.length ? hello.rec_apps_body : hello.rec_apps_empty}</p>
          <ul className="fr-apps">
            {shown.map((a) => (
              <li key={a.package}>
                <label className="fr-app">
                  <input type="checkbox" checked={!!ticked[a.package]} onChange={(e) => setTicked({ ...ticked, [a.package]: e.target.checked })} />
                  <span>{a.label}</span>
                </label>
              </li>
            ))}
          </ul>
          {note && <p className="fr-body" role="alert">{note}</p>}
        </div>
        <div className="fr-actions">
          <Button variant="primary" className="fr-primary" disabled={busy} onClick={count === 0 ? onDone : () => void confirm()}>
            {primary}
          </Button>
        </div>
      </div>
    );
  }

  const text =
    stage === "why"
      ? { title: hello.rec_why_title, body: hello.rec_why_body, primary: hello.rec_why_primary, secondary: hello.rec_why_secondary, onPrimary: () => openSettings("waiting"), onSecondary: onDone }
      : stage === "waiting"
        ? { title: hello.rec_wait_title, body: hello.rec_wait_body, primary: hello.rec_wait_primary, secondary: hello.rec_wait_secondary, onPrimary: () => openSettings("waiting"), onSecondary: onDone }
        : { title: hello.rec_denied_title, body: hello.rec_denied_body, primary: hello.rec_denied_primary, secondary: hello.rec_denied_secondary, onPrimary: onDone, onSecondary: () => openSettings("waiting") };
  return (
    <div className="fr-col" data-stage={stage}>
      <div className="fr-text">
        <h1 className="fr-h1">{text.title}</h1>
        <p className="fr-body fr-body-lg">{text.body}</p>
        {note && <p className="fr-body" role="alert">{note}</p>}
      </div>
      <div className="fr-actions fr-actions-start">
        <Button variant="primary" className="fr-primary" onClick={text.onPrimary}>
          {text.primary}
        </Button>
        <Button variant="ghost" className="fr-quiet" onClick={text.onSecondary}>
          {text.secondary}
        </Button>
      </div>
    </div>
  );
}

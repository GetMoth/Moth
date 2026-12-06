import { useCallback, useEffect, useState } from "react";
import { useApi } from "../../api";
import type { FirstRunCopy } from "../../bindings/FirstRunCopy";
import type { PhoneFoundApp } from "../../bindings/PhoneFoundApp";
import type { PhoneFoundView } from "../../bindings/PhoneFoundView";
import { Button } from "../../components/Button";
import { Cover } from "../../components/Cover";
import { Icon } from "../../components/Icon";
import { tp } from "../../i18n/t";
import { messageOf } from "../../shell/useUndoable";
import { Dots } from "./parts";
import { PhoneScreen, Status } from "./phoneParts";
import { useScreenActions } from "./screenActions";

type Stage = "loading" | "ask" | "waiting" | "denied" | "found" | "none";

const stageOf = (v: PhoneFoundView): Stage => (!v.usage_access ? "ask" : v.apps.some((a) => a.is_game) ? "found" : "none");

export type PhoneGamesProps = { copy: FirstRunCopy; onBack: () => void; onNext: () => void };

/** Phone step 2: usage access (ask, back without it, or on), then tick which apps are games. Every state can be skipped. */
export function PhoneGames({ copy, onBack, onNext }: PhoneGamesProps) {
  const api = useApi();
  const c = copy.phone;
  const [stage, setStage] = useState<Stage>("loading");
  const [apps, setApps] = useState<PhoneFoundApp[]>([]);
  const [ticked, setTicked] = useState<Record<string, boolean>>({});
  const [busy, setBusy] = useState(false);
  const [note, setNote] = useState<string | null>(null);

  const show = useCallback((v: PhoneFoundView, from: Stage) => {
    const games = v.apps.filter((a) => a.is_game);
    setApps(games);
    setTicked(Object.fromEntries(games.map((a) => [a.package, a.ticked])));
    const next = stageOf(v);
    setStage(next === "ask" && from === "waiting" ? "denied" : next);
  }, []);

  useEffect(() => {
    let live = true;
    api.getPhoneFound().then(
      (v) => live && show(v, "loading"),
      (e: unknown) => {
        if (!live) return;
        setNote(messageOf(e));
        setStage("ask");
      },
    );
    return () => {
      live = false;
    };
  }, [api, show]);

  useEffect(() => {
    if (stage !== "waiting") return;
    const back = () => {
      if (document.visibilityState !== "visible") return;
      api.getPhoneFound().then((v) => show(v, "waiting"), () => setStage("denied"));
    };
    document.addEventListener("visibilitychange", back);
    return () => document.removeEventListener("visibilitychange", back);
  }, [stage, api, show]);

  const openSettings = () => {
    setNote(null);
    api.openUsageSettings().then(
      () => setStage("waiting"),
      (e: unknown) => setNote(messageOf(e)),
    );
  };

  const count = apps.filter((a) => ticked[a.package]).length;
  const confirm = async () => {
    setBusy(true);
    setNote(null);
    try {
      const items = apps.filter((a) => ticked[a.package]).map((a) => ({ package: a.package, label: a.label, choice: a.matched ? { kind: "same_game" as const, appid: a.matched.appid } : { kind: "new_game" as const } }));
      const r = await api.addPhoneGames(items);
      setBusy(false);
      if (r.failed.length) setNote(r.failed.map((f) => f.reason).join(" · "));
      else onNext();
    } catch (e) {
      setBusy(false);
      setNote(messageOf(e));
    }
  };

  const found = stage === "found";
  const primaryAction = found ? (count === 0 ? onNext : () => void confirm()) : stage === "none" ? onNext : openSettings;
  useScreenActions({ primary: primaryAction, skip: onNext });

  const dots = <Dots copy={copy} step="phone_games" phone />;
  const back = { label: c.back, onClick: onBack };
  const skip = (
    <Button variant="ghost" className="fr-quiet" disabled={busy} onClick={onNext}>
      {c.skip}
    </Button>
  );
  const alert = note && (
    <p className="pf-status" role="alert">
      <Icon name="warning-circle" />
      <span>{note}</span>
    </p>
  );

  if (stage === "loading") return <PhoneScreen dots={dots} title={c.ask_title} back={back} actions={skip} />;

  if (found)
    return (
      <PhoneScreen
        dots={dots}
        title={c.found_title}
        body={c.found_body}
        middle={
          <>
            <ul className="pf-apps">
              {apps.map((a) => (
                <li key={a.package}>
                  <label className="pf-app">
                    <input type="checkbox" checked={!!ticked[a.package]} onChange={(e) => setTicked({ ...ticked, [a.package]: e.target.checked })} />
                    <span className="pf-app-icon">{a.matched ? <Cover name={a.matched.name} appid={a.matched.appid} thumb={240} radius="8px" /> : <Icon name="device-mobile" />}</span>
                    <span className="pf-app-text">
                      <b>{a.label}</b>
                      <span data-joined={a.matched ? "" : undefined}>
                        {a.matched && <Icon name="link-simple" />}
                        {a.add_note}
                      </span>
                    </span>
                    {a.hours_label && <span className="pf-app-h">{a.hours_label}</span>}
                  </label>
                </li>
              ))}
            </ul>
            {alert}
          </>
        }
        primary={{ label: count === 0 ? c.continue_label : tp(count, "Count {} game", "Count {} games"), onClick: primaryAction, disabled: busy }}
        actions={skip}
        back={back}
      />
    );

  if (stage === "none")
    return (
      <PhoneScreen
        dots={dots}
        title={c.none_title}
        body={c.none_body}
        middle={
          <Status icon="check-circle" tone="ok">
            {c.none_status}
          </Status>
        }
        primary={{ label: c.continue_label, onClick: onNext }}
        back={back}
      />
    );

  if (stage === "denied")
    return (
      <PhoneScreen
        dots={dots}
        title={c.denied_title}
        body={c.denied_body}
        middle={
          <>
            <Status icon="warning-circle">{c.denied_status}</Status>
            {alert}
          </>
        }
        primary={{ label: c.open_again, icon: "gear-six", onClick: openSettings }}
        actions={
          <>
            <Button variant="secondary" icon="hand" onClick={onNext}>
              {c.by_hand}
            </Button>
            {skip}
          </>
        }
        back={back}
      />
    );

  return (
    <PhoneScreen
      dots={dots}
      title={c.ask_title}
      body={c.ask_body}
      middle={
        <>
          <ol className="pf-howto">
            {c.ask_steps.map((s, i) => (
              <li key={s}>
                <span>{i + 1}</span>
                {s}
              </li>
            ))}
          </ol>
          {alert}
        </>
      }
      primary={{ label: c.open_settings, icon: "gear-six", onClick: openSettings }}
      actions={skip}
      back={back}
    />
  );
}

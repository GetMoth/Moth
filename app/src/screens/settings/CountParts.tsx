import { useEffect, useRef, useState } from "react";
import { Switch } from "../../components/Switch";
import { useApi } from "../../api";
import { t } from "../../i18n/t";

/** "See what's sent": what the next count would send in plain words, or "Nothing is sent." when counting is off. */
export function CountRequest() {
  const api = useApi();
  const [line, setLine] = useState<string | null | undefined>(undefined);
  useEffect(() => {
    let live = true;
    void api.getCountRequest().then((l) => live && setLine(l), () => live && setLine(null));
    return () => {
      live = false;
    };
  }, [api]);
  if (line === undefined) return null;
  return (
    <div className="st-count-req">
      {line === null ? (
        <p>{t("Nothing is sent.")}</p>
      ) : (
        <>
          <p>{t("Once a day, Moth sends:")}</p>
          <ul>
            <li>{t("your device type")}</li>
            <li>{t("your Moth version")}</li>
            <li>{t("how many devices you sync")}</li>
          </ul>
          <p>{t("Never your name, an ID or your games.")}</p>
        </>
      )}
    </div>
  );
}

/** The switch line, with "See what's sent" folding the request open under it. */
export function CountSwitchText({ open, onToggle }: { open: boolean; onToggle: () => void }) {
  return (
    <span className="st-row-sub">
      {t("Anonymous, once a day. No ID, no game data.")}{" "}
      <button type="button" className="st-count-see" aria-expanded={open} onClick={onToggle}>
        {t("See what's sent")}
      </button>
    </span>
  );
}

/** First run's last step: the count switch on one line. Turning it answers the count question; finishing setup with it shown answers it as it stands. `onShown` runs once the line is on screen. */
export function CountLine({ onShown }: { onShown?: () => void }) {
  const api = useApi();
  const [on, setOn] = useState<boolean | null>(null);
  const [seeing, setSeeing] = useState(false);
  useEffect(() => {
    let live = true;
    void api.getUpdateView().then((v) => live && setOn(v.count_me), () => undefined);
    return () => {
      live = false;
    };
  }, [api]);
  const shown = on !== null;
  const latest = useRef(onShown);
  useEffect(() => {
    latest.current = onShown;
  });
  useEffect(() => {
    if (shown) latest.current?.();
  }, [shown]);
  if (on === null) return null;
  const flip = (next: boolean) => void api.answerCount(next).then(() => setOn(next), () => undefined);
  return (
    <div className="fr-count">
      <div className="fr-count-row">
        <Switch label={t("Add me to Moth's user count")} checked={on} onChange={flip} />
        <p>
          <b>{t("Add me to Moth's user count")}</b> · {t("Anonymous, once a day.")}{" "}
          <button type="button" className="st-count-see" aria-expanded={seeing} onClick={() => setSeeing((o) => !o)}>
            {t("See what's sent")}
          </button>
        </p>
      </div>
      {seeing && <CountRequest key={String(on)} />}
    </div>
  );
}

import { useCallback, useContext, useEffect, useRef, useState } from "react";
import { useApi } from "../../api";
import type { PhoneGamesView } from "../../bindings/PhoneGamesView";
import { Button } from "../../components/Button";
import { ChoiceSelect } from "../../components/Input";
import { UsageAccessDialog } from "../../dialogs/UsageAccessDialog";
import { Section } from "./Section";
import { ShellContext } from "../../shell/context";
import { messageOf } from "../../api/errors";
import { t, tp } from "../../i18n/t";

function Row({ label, sub, children }: { label: string; sub?: string; children?: React.ReactNode }) {
  return (
    <div className="st-row">
      <span className="st-row-text">
        <span className="st-row-label">{label}</span>
        {sub && <span className="st-row-sub">{sub}</span>}
      </span>
      {children}
    </div>
  );
}

/** Settings -> Devices on a phone: which installed apps count as which library game. Renders nothing off the phone. */
export function PhoneGames({ link = false }: { link?: boolean } = {}) {
  const shell = useContext(ShellContext);
  const api = useApi();
  const [view, setView] = useState<PhoneGamesView | null>(null);
  const [note, setNote] = useState<string | null>(null);
  const [explain, setExplain] = useState(false);
  const [picked, setPicked] = useState<Record<string, string>>({});
  const [ticked, setTicked] = useState<Record<string, boolean>>({});
  const [adding, setAdding] = useState(false);

  const issued = useRef(0);
  const applied = useRef(0);
  const take = useCallback((id: number, next: PhoneGamesView) => {
    if (id < applied.current) return;
    applied.current = id;
    setView(next);
  }, []);

  useEffect(() => {
    const read = () => {
      const id = ++issued.current;
      void api.getPhoneGames().then((v) => take(id, v), () => undefined);
    };
    read();
    const onVisible = () => {
      if (document.visibilityState === "visible") read();
    };
    document.addEventListener("visibilitychange", onVisible);
    return () => document.removeEventListener("visibilitychange", onVisible);
  }, [api, take]);

  const apply = (job: () => Promise<PhoneGamesView>) => {
    setNote(null);
    job().then((v) => take(++issued.current, v), (e) => setNote(messageOf(e)));
  };

  if (!view?.available) return null;
  const found = view.apps.filter((a) => a.game && !view.suggestions.some((s) => s.package === a.package));
  const wanted = found.filter((a) => ticked[a.package] ?? true);
  const addFound = async () => {
    setNote(null);
    setAdding(true);
    try {
      let next = view;
      for (const app of wanted) {
        const appid = (await api.addGame(app.label, null, "library")).card?.appid;
        if (appid) next = await api.setPhoneGame(app.package, appid);
      }
      take(++issued.current, next);
    } catch (e) {
      setNote(messageOf(e));
    }
    setAdding(false);
  };
  const options = [{ value: "", label: t("Pick a game") }, ...view.games.map((g) => ({ value: g.appid, label: g.name }))];
  return (
    <Section head={{ id: "phone-games", title: t("Phone games"), description: t("Counts the apps you pair with a game and ignores every other app.") }}>
      {explain && (
        <UsageAccessDialog
          onLater={() => setExplain(false)}
          onOpen={() => {
            setExplain(false);
            void api
              .openUsageSettings()
              .then(() => {
                const id = ++issued.current;
                return api.getPhoneGames().then((v) => take(id, v));
              })
              .catch((e: unknown) => setNote(messageOf(e)));
          }}
        />
      )}
      <Row label={t("Usage access")} sub={view.usage_access ? t("Allowed. Moth can see when a paired game was open.") : t("Android asks you to allow this in its own settings.")}>
        {!view.usage_access && (
          <Button size="sm" variant="secondary" onClick={() => setExplain(true)}>
            {t("Grant")}
          </Button>
        )}
      </Row>
      {found.length > 0 && link ? (
        <Row label={t("Games found on this phone · {}", found.length)} sub={t("Tick and add them in your Library.")}>
          <Button size="sm" variant="secondary" onClick={() => shell?.go("library")}>
            {t("Open Library")}
          </Button>
        </Row>
      ) : found.length > 0 && (
        <>
          <Row label={t("Games found on this phone")} sub={t("Tick the ones to add to your library and count. Moth only looks at apps Android lists as games.")} />
          {found.map((a) => (
            <label key={a.package} className="st-row st-found">
              <span className="st-row-text">
                <span className="st-row-label">{a.label}</span>
              </span>
              <input type="checkbox" checked={ticked[a.package] ?? true} onChange={(e) => setTicked({ ...ticked, [a.package]: e.target.checked })} />
            </label>
          ))}
          <Row label="">
            <Button size="sm" variant="primary" disabled={adding || wanted.length === 0} onClick={() => void addFound()}>
              {tp(wanted.length, "Add {} game", "Add {} games")}
            </Button>
          </Row>
        </>
      )}
      {view.mapped.map((m) => (
        <Row key={m.package} label={m.name} sub={m.label}>
          <Button size="sm" variant="ghost" onClick={() => apply(() => api.removePhoneGame(m.package))}>
            {t("Remove")}
          </Button>
        </Row>
      ))}
      {view.suggestions.map((s) => (
        <Row key={s.package} label={t("{} is {}?", s.label, s.name)} sub={t("Same title as a game in your library.")}>
          <Button size="sm" variant="secondary" onClick={() => apply(() => api.setPhoneGame(s.package, s.appid))}>
            {t("Yes, count it")}
          </Button>
        </Row>
      ))}
      {view.apps
        .filter((a) => !view.suggestions.some((s) => s.package === a.package))
        .map((a) => (
          <Row key={a.package} label={a.label} sub={a.package}>
            <span className="st-row-actions">
              <ChoiceSelect className="input st-pick-select" title={a.label} aria-label={t("Game for {}", a.label)} options={options} value={picked[a.package] ?? ""} onChange={(e) => setPicked({ ...picked, [a.package]: e.target.value })} />
              <Button size="sm" variant="secondary" disabled={!picked[a.package]} onClick={() => apply(() => api.setPhoneGame(a.package, picked[a.package] ?? ""))}>
                {t("Pair")}
              </Button>
            </span>
          </Row>
        ))}
      {note && (
        <p className="st-row-sub" role="alert">
          {note}
        </p>
      )}
    </Section>
  );
}

import { useCallback, useEffect, useRef, useState } from "react";
import { useApi } from "../api";
import type { PageGame } from "../bindings/PageGame";
import type { PublicPageView } from "../bindings/PublicPageView";
import { Button } from "../components/Button";
import { coverImage, useCoverUrlsVersion } from "../components/coverImage";
import { Dialog } from "../components/Dialog";
import { Icon } from "../components/Icon";
import { LoadFailed } from "../components/LoadFailed";
import { ProfilePicture } from "../components/ProfilePicture";
import { t } from "../i18n/t";
import { wantSection } from "../screens/settings/target";
import { useShell } from "../shell/context";
import { useSingleFlight } from "../shell/useSingleFlight";
import { messageOf, useUndoable } from "../shell/useUndoable";

const art = (c: { name: string; appid: string }) => ({ backgroundImage: coverImage(c.name, c.appid) });

function Header({ view }: { view: PublicPageView }) {
  return (
    <div className="pp-who">
      <span className="pp-avatar">
        <ProfilePicture url={view.avatar_url}>{view.initial}</ProfilePicture>
      </span>
      <div className="pp-name">
        <span>{view.name}</span>
        <span>
          {view.handle && <span>@{view.handle}</span>}
          {view.kind && <span className="pp-kind">· {view.kind}</span>}
        </span>
      </div>
    </div>
  );
}

function Top({ title, games }: { title: string; games: PageGame[] }) {
  return (
    <div className="pp-block">
      <span className="pp-label">{title}</span>
      <div className="pp-top">
        {games.map((g) => (
          <div key={g.cover.appid}>
            <span className="pp-cover" role="img" aria-label={g.cover.name} style={art(g.cover)} />
            <span className="pp-game">{g.cover.name}</span>
            {g.hours_label && <span className="pp-hours">{g.hours_label}</span>}
          </div>
        ))}
      </div>
    </div>
  );
}

function Body({ view, onRewind }: { view: PublicPageView; onRewind: () => void }) {
  return (
    <div className="pp-body">
      <div className="pp-top-row">
        <Header view={view} />
        <Button variant="primary" icon="play" disabled={!view.rewind_playable} onClick={onRewind}>
          {view.rewind_label}
        </Button>
      </div>
      {view.stats.length > 0 && (
        <div className="pp-stats">
          {view.stats.map((s) => (
            <div key={s.label}>
              <span>{s.value}</span>
              <span>{s.label}</span>
            </div>
          ))}
        </div>
      )}
      {view.playing && (
        <div className="pp-playing">
          <span className="pp-cover pp-cover-sm" role="img" aria-label={view.playing.cover.name} style={art(view.playing.cover)} />
          <span>
            <span>{view.playing.label}</span>
            <span>{view.playing.cover.name}</span>
          </span>
        </div>
      )}
      {view.top.length > 0 && <Top title={view.top_title} games={view.top} />}
      {view.finished.length > 0 && (
        <div className="pp-block">
          <span className="pp-label">{view.finished_title}</span>
          <div className="pp-fin">
            {view.finished.map((c) => (
              <span key={c.appid} className="pp-cover pp-cover-fin" role="img" aria-label={c.name} title={c.name} style={art(c)} />
            ))}
          </div>
        </div>
      )}
    </div>
  );
}

export function PublicPageDialog({ onClose }: { onClose: () => void }) {
  useCoverUrlsVersion();
  const api = useApi();
    const shell = useShell();
  const undoable = useUndoable();
  const { revision } = shell;
  const [view, setView] = useState<PublicPageView | null>(null);
  const [error, setError] = useState<string | null>(null);
  const seq = useRef(0);
  const load = useCallback(() => {
    const id = ++seq.current;
    return api.getPublicPageView().then(
      (v) => {
        if (id !== seq.current) return;
        setView(v);
        setError(null);
      },
      (e: unknown) => id === seq.current && setError(messageOf(e)),
    );
  }, [api]);
  useEffect(() => {
    void load();
  }, [load, revision]);

  const { once } = useSingleFlight();
  const makePublic = () => once(() => undoable(() => api.setSetting("public_rewind_link", "on")));
  const change = () => {
    wantSection("share");
    onClose();
    shell.go("settings");
  };
  const rewind = () => {
    if (!view) return;
    onClose();
    shell.openRewind({ kind: "year", year: view.rewind_year });
  };

  return (
    <Dialog title={t("Public page")} hideTitle={!error} closeLabel={t("Close")} onClose={onClose} className="pp-dialog">
      {error && <LoadFailed message={error} onRetry={() => {
          setError(null);
          void load();
        }} />}
      {view && (
        <>
          {view.address && (
            <div className="pp-bar">
              <Icon name="globe-simple" />
              <span>{view.address}</span>
              {view.address_note && <span className="pp-note">{view.address_note}</span>}
            </div>
          )}
          {view.banner && (
            <div className="pp-banner">
              <Icon name="eye-slash" />
              <span>
                <strong>{view.banner.title}</strong> {view.banner.body}
              </span>
              <Button size="sm" onClick={() => void makePublic()}>
                {view.banner.cta}
              </Button>
            </div>
          )}
          <Body view={view} onRewind={rewind} />
          <div className="pp-foot">
            <span>{view.footer}</span>
            <Button variant="ghost" size="sm" onClick={change}>
              {view.change_label}
            </Button>
          </div>
        </>
      )}
    </Dialog>
  );
}

import { useEffect, useState } from "react";
import { useApi } from "../../api";
import type { CloudView } from "../../bindings/CloudView";
import type { Service } from "../../bindings/Service";
import { Button } from "../../components/Button";
import { Icon } from "../../components/Icon";
import { Input } from "../../components/Input";
import { useToast } from "../../components/toast-context";
import { useShell } from "../../shell/context";
import { messageOf } from "../../shell/useUndoable";
import { t } from "../../i18n/t";

/** "Also on" (Phase 14f): the game's cloud links, "Play on Xbox Cloud", and adding one by pasting the
 *  service's link. Every word comes from Rust. */
export function CloudLinks({ appid, name, openAdd = 0 }: { appid: string; name: string; /** Counts up each time the `···` menu asks for the add form. */ openAdd?: number }) {
  const api = useApi();
  const toast = useToast();
  const { revision, bumpRevision } = useShell();
  const [view, setView] = useState<CloudView | null>(null);
  const [manual, setManual] = useState(false);
  const [closedAt, setClosedAt] = useState(0);
  const adding = manual || openAdd > closedAt;
  const setAdding = (on: boolean) => {
    setManual(on);
    if (!on) setClosedAt(openAdd);
  };
  const [link, setLink] = useState("");
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    api.getCloudLinks(appid).then(
      (v) => live && setView(v),
      () => live && setView(null),
    );
    return () => {
      live = false;
    };
  }, [api, appid, revision]);
  if (!view || (view.links.length === 0 && !adding)) return null;

  const add = () => {
    api.addCloudLink(appid, link).then(
      (change) => {
        setView(change.view);
        setAdding(false);
        setLink("");
        setError(null);
        toast(change.toast);
      },
      (e: unknown) => setError(messageOf(e)),
    );
  };
  const play = (service: Service, label: string) => {
    api.playCloud(appid, service).then(
      () => {
        toast(t("{}: recording {}. {}", label, name, view.note));
        bumpRevision();
      },
      (e: unknown) => toast(messageOf(e)),
    );
  };

  return (
    <div className="cd-cloud" aria-label={view.title} role="group">
      {view.links.length > 0 && <span className="cd-cloud-title">{view.title}</span>}
      {view.links.map((l) => (
        <div key={l.service} className="cd-starts">
          <span className="cd-install">
            <Icon name="cloud" />
            {l.name}
          </span>
          <span className="cd-handoffs">
            <Button size="sm" variant="secondary" icon="play" onClick={() => play(l.service, l.play_label)}>
              {l.play_label}
            </Button>
            <Button size="sm" variant="ghost" aria-label={`${l.remove_label} ${l.name}`} onClick={() => void api.removeCloudLink(appid, l.service).then((c) => (setView(c.view), toast(c.toast)), (e: unknown) => toast(messageOf(e)))}>
              {l.remove_label}
            </Button>
          </span>
        </div>
      ))}
      {adding ? (
        <div className="cd-cloud-add">
          <Input label={view.add_hint} placeholder="https://" value={link} onChange={(e) => setLink(e.target.value)} />
          {error && (
            <p className="dg-how-error" role="alert">
              {error}
            </p>
          )}
          <span className="cd-handoffs">
            <Button size="sm" variant="secondary" disabled={!link.trim()} onClick={add}>
              {t("Add")}
            </Button>
            <Button size="sm" variant="ghost" onClick={() => (setAdding(false), setError(null))}>
              {t("Cancel")}
            </Button>
          </span>
        </div>
      ) : (
        view.links.length > 0 && (
        <Button size="sm" variant="ghost" icon="cloud" onClick={() => setAdding(true)}>
          {view.add_label}
        </Button>
        )
      )}
    </div>
  );
}

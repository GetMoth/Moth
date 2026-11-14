import { useEffect, useState } from "react";
import { useApi } from "../../api";
import type { AboutSection } from "../../bindings/AboutSection";
import type { ReleaseNotes } from "../../bindings/ReleaseNotes";
import type { UpdateView } from "../../bindings/UpdateView";
import { Button } from "../../components/Button";
import { LoadFailed } from "../../components/LoadFailed";
import { Switch } from "../../components/Switch";
import { useToast } from "../../components/toast-context";
import { messageOf } from "../../shell/useUndoable";
import { WhatsNewDialog } from "../../shell/WhatsNewDialog";
import { DeviceChip } from "./DeviceChip";
import { t } from "../../i18n/t";

/** Settings > About: the version and its notes, Check now, Check automatically (this device only), and Update with the notes first. */
export function UpdateRows({ about }: { about: AboutSection }) {
  const api = useApi();
  const toast = useToast();
  const [view, setView] = useState<UpdateView | null>(null);
  const [busy, setBusy] = useState(false);
  const [confirming, setConfirming] = useState(false);
  const [notes, setNotes] = useState<ReleaseNotes | null>(null);

  const [loadError, setLoadError] = useState<string | null>(null);
  const [attempt, setAttempt] = useState(0);

  useEffect(() => {
    let live = true;
    api.getUpdateView().then(
      (v) => {
        if (!live) return;
        setLoadError(null);
        setView(v);
      },
      (e: unknown) => live && setLoadError(messageOf(e)),
    );
    return () => {
      live = false;
    };
  }, [api, attempt]);

  if (!view) return loadError ? <LoadFailed message={loadError} onRetry={() => setAttempt((n) => n + 1)} /> : null;
  const check = () => {
    setBusy(true);
    api
      .checkForUpdate()
      .then(setView, (e: unknown) => toast(messageOf(e)))
      .finally(() => setBusy(false));
  };
  const install = () => {
    setConfirming(false);
    setBusy(true);
    api
      .installUpdate()
      .then(
        (o) => {
          toast(o.toast);
          if (o.restart_pending) return api.getUpdateView().then(setView);
        },
        (e: unknown) => toast(messageOf(e)),
      )
      .finally(() => setBusy(false));
  };
  const setAuto = (on: boolean) => {
    api.setSetting("check_for_updates", on ? "on" : "off").then(() => setView((v) => (v ? { ...v, auto_check: on } : v)), (e: unknown) => toast(messageOf(e)));
  };
  const whatsNew = () => {
    api.getWhatsNew().then(
      (n) => {
        const found = n ?? view.notes;
        if (found) setNotes(found);
        else toast(t("Nothing to show for this version yet."));
      },
      (e: unknown) => toast(messageOf(e)),
    );
  };
  return (
    <>
      <div className="st-row st-about-head" data-row="version">
        <span className="st-row-text">
          <span className="st-row-label">{about.headline}</span>
          <span className="st-row-sub">{about.installed_line}</span>
        </span>
        <Button size="sm" variant="ghost" onClick={whatsNew}>
          {about.whats_new_label}
        </Button>
      </div>
      <div className="st-row" data-row="update" data-status={view.status}>
        <span className="st-row-text">
          <span className="st-row-sub">{view.status === "available" || view.status === "failed" || view.status === "notice_only" || view.status === "restart_pending" ? view.sub : view.checked_line}</span>
        </span>
        <Button size="sm" variant="secondary" icon="arrows-clockwise" disabled={busy} onClick={check}>
          {view.check_label}
        </Button>
        {view.install_label && (
          <Button size="sm" disabled={busy} onClick={() => setConfirming(true)}>
            {view.install_label}
          </Button>
        )}
      </div>
      <div className="st-row" data-row="update-auto">
        <span className="st-row-text">
          <span className="st-row-head">
            <span className="st-row-label">{view.auto_check_label}</span>
            <DeviceChip />
          </span>
          <span className="st-row-sub">{view.auto_check_sub}</span>
        </span>
        <Switch label={view.auto_check_label} checked={view.auto_check} onChange={setAuto} />
      </div>
      {confirming && view.notes && (
        <WhatsNewDialog notes={view.notes} heading={view.notes_heading} confirm={view.install_label ?? t("Update")} onConfirm={install} onClose={() => setConfirming(false)} />
      )}
      {notes && <WhatsNewDialog notes={notes} heading={view.notes_heading} onClose={() => setNotes(null)} />}
    </>
  );
}

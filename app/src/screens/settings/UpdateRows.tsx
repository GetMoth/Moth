import { useCallback, useContext, useEffect, useState } from "react";
import { useApi } from "../../api";
import type { AboutSection } from "../../bindings/AboutSection";
import type { ReleaseNotes } from "../../bindings/ReleaseNotes";
import type { UpdateView } from "../../bindings/UpdateView";
import { Button } from "../../components/Button";
import { LoadFailed } from "../../components/LoadFailed";
import { Switch } from "../../components/Switch";
import { useToast } from "../../components/toast-context";
import { ShellContext } from "../../shell/context";
import { messageOf } from "../../shell/useUndoable";
import { WhatsNewDialog } from "../../shell/WhatsNewDialog";
import { DeviceChip } from "./DeviceChip";
import { CountRequest, CountSwitchText } from "./CountParts";
import { t } from "../../i18n/t";
import { onInstallRequest, takeInstallRequest } from "../../shell/updateRetry";

/**
 * Settings > About: the version and its own notes, Look for updates, the automatic switch (this device only), and Update
 * with the newer notes first. While Moth closes for the Windows installer the buttons stay busy; an installer that stops
 * with an error frees them and the row shows the error. An Update from a failed-install notice installs at once.
 */
export function UpdateRows({ about }: { about: AboutSection }) {
  const api = useApi();
  const toast = useToast();
  const shell = useContext(ShellContext);
  const revision = shell?.revision ?? 0;
  const [view, setView] = useState<UpdateView | null>(null);
  const [busy, setBusy] = useState(false);
  const [confirming, setConfirming] = useState(false);
  const [notes, setNotes] = useState<ReleaseNotes | null>(null);
  const [seeing, setSeeing] = useState(false);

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
  }, [api, attempt, revision]);

  const install = useCallback(() => {
    setConfirming(false);
    setBusy(true);
    api
      .installUpdate()
      .then(
        (o) => {
          toast(o.toast);
          return o.quitting;
        },
        (e: unknown) => {
          toast(messageOf(e));
          return false;
        },
      )
      .then((closing) => {
        if (closing) return;
        setBusy(false);
        setAttempt((n) => n + 1);
      });
  }, [api, toast]);

  useEffect(
    () =>
      api.onUpdateFailed(() => {
        setBusy(false);
        setAttempt((n) => n + 1);
      }),
    [api],
  );

  const canInstall = !!view?.install_label && !busy;
  useEffect(() => {
    if (!canInstall) return;
    const run = () => takeInstallRequest() && install();
    run();
    return onInstallRequest(run);
  }, [canInstall, install]);

  if (!view) return loadError ? <LoadFailed message={loadError} onRetry={() => setAttempt((n) => n + 1)} /> : null;
  const check = () => {
    setBusy(true);
    api
      .checkForUpdate()
      .then(setView, (e: unknown) => toast(messageOf(e)))
      .finally(() => setBusy(false));
  };
  const setAuto = (on: boolean) => {
    api.setSetting("check_for_updates", on ? "on" : "off").then(() => setView((v) => (v ? { ...v, auto_check: on } : v)), (e: unknown) => toast(messageOf(e)));
  };
  const setCount = (on: boolean) => {
    api
      .answerCount(on)
      .then(
        () => {
          setView((v) => (v ? { ...v, count_me: on, count_note_seen: true } : v));
          shell?.bumpRevision();
        },
        (e: unknown) => toast(messageOf(e)),
      );
  };
  const whatsNew = () => {
    if (about.notes) setNotes(about.notes);
    else toast(t("This version has no release notes."));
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
          <Button size="sm" disabled={busy} onClick={() => (view.notes ? setConfirming(true) : install())}>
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
      <div className="st-row" data-row="count-me">
        <span className="st-row-text">
          <span className="st-row-head">
            <span className="st-row-label">{t("Add me to Moth's user count")}</span>
            <DeviceChip />
          </span>
          <CountSwitchText open={seeing} onToggle={() => setSeeing((o) => !o)} />
          {seeing && <CountRequest key={String(view.count_me)} />}
        </span>
        <Switch label={t("Add me to Moth's user count")} checked={view.count_me} onChange={setCount} />
      </div>
      {confirming && view.notes && (
        <WhatsNewDialog notes={view.notes} confirm={view.install_label ?? t("Update")} onConfirm={install} onClose={() => setConfirming(false)} />
      )}
      {notes && <WhatsNewDialog notes={notes} onClose={() => setNotes(null)} />}
    </>
  );
}

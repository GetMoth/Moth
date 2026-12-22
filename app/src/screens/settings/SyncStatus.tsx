import { useCallback, useEffect, useRef, useState } from "react";
import { useApi } from "../../api";
import type { SyncStatusView } from "../../bindings/SyncStatusView";
import { Button } from "../../components/Button";
import { Switch } from "../../components/Switch";
import { messageOf } from "../../api/errors";
import { promptsFor } from "../../pad/prompts";
import { usePadAction } from "../../pad/usePadAction";
import { usePrompts } from "../../pad/usePrompts";
import { useDisplay } from "../../shell/display";
import { useSyncFix } from "../../shell/useSyncFix";
import { CLIPBOARD_CLEAR_MS, clearIfHolding } from "./clipboardClear";
import { Section } from "./Section";
import { DriveRow, KeyRows, PeerRows, SetupNote } from "./SyncRows";
import { recordSync, useFailedSync } from "./syncOutcome";
import { useSyncSetup } from "./useSyncSetup";
import { t } from "../../i18n/t";

/** Settings > Devices > the Sync row: the one place to set up device sync. Every word comes from Rust. */
export function SyncStatus({ onBack, onPair }: { onBack: () => void; onPair: () => void }) {
  const api = useApi();
  const [view, setView] = useState<SyncStatusView | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [note, setNote] = useState<string | null>(null);
  const failed = useFailedSync(api);
  const failures = failed?.failures ?? [];
  const problems = failed && failed.problems.length > failures.length ? failed.problems.join(" ") : null;
  const setup = useSyncSetup();
  const fix = useSyncFix(onPair);

  const issued = useRef(0);
  const applied = useRef(0);
  const take = useCallback((id: number, next: SyncStatusView) => {
    if (id < applied.current) return false;
    applied.current = id;
    setView(next);
    return true;
  }, []);
  const load = useCallback(() => {
    const id = ++issued.current;
    return api.getSyncStatus().then(
      (v) => {
        if (take(id, v)) setError(null);
      },
      (e) => {
        if (id >= applied.current) setError(messageOf(e));
      },
    );
  }, [api, take]);
  useEffect(() => {
    void load();
    const t = setInterval(() => void (document.hidden ? undefined : load()), 10_000);
    return () => clearInterval(t);
  }, [load]);

  const apply = (job: () => Promise<SyncStatusView>) => {
    setError(null);
    return job().then((v) => take(++issued.current, v), (e) => setError(messageOf(e)));
  };

  const syncing = useRef(false);
  const syncNow = () => {
    if (syncing.current) return;
    syncing.current = true;
    setError(null);
    api.syncDevicesNow().then(
      (r) => {
        recordSync(api, { failures: r.failures, problems: r.problems, thrown: null });
        setNote(null);
        return load();
      },
      (e) => recordSync(api, { failures: [], problems: [], thrown: messageOf(e) }),
    ).finally(() => {
      syncing.current = false;
    });
  };

  const copyCode = () => {
    api.showSyncCode().then(
      (code) =>
        navigator.clipboard.writeText(code).then(
          () => {
            setNote(t("Copied. Cleared from the clipboard in {} s.", CLIPBOARD_CLEAR_MS / 1000));
            setTimeout(() => void clearIfHolding(code), CLIPBOARD_CLEAR_MS);
          },
          () => setNote(t("Copying was blocked. Use Show code instead.")),
        ),
      (e) => setError(messageOf(e)),
    );
  };

  const { tv } = useDisplay();
  const root = useRef<HTMLElement>(null);
  const ready = view !== null;
  useEffect(() => {
    if (!tv || !ready || (root.current?.contains(document.activeElement) && document.activeElement !== root.current)) return;
    root.current?.querySelector<HTMLElement>("[data-pad-start]")?.focus({ preventScroll: true });
  }, [tv, ready]);
  usePrompts("sync-status", promptsFor("sync-status"), 1);
  usePadAction("pad-y", () => (view?.sync_now_enabled && syncNow(), true));
  usePadAction("pad-x", () => (onPair(), true));
  usePadAction("back", () => (onBack(), true));

  if (!view) {
    return (
      <section className="st-page ss" aria-label={t("Sync status")} ref={root}>
        <Button variant="ghost" icon="caret-left" className="st-phone-back ss-back" onClick={onBack}>
          {t("Settings · Devices")}
        </Button>
        {error && <p role="alert" className="st-note">{error}</p>}
      </section>
    );
  }
  const folder = view.ways.folder;
  const shownFailures = failures.length > 0 ? failures : (view.last_problems?.failures ?? []);
  const troubled = (failed !== null || shownFailures.length > 0) && view.status === "ok";
  return (
    <section className="st-page ss" aria-labelledby="ss-title" ref={root}>
      <Button variant="ghost" icon="caret-left" className="st-phone-back ss-back" onClick={onBack}>
        {view.back_label}
      </Button>
      <header className="ss-top">
        <span className="ss-dot" data-state={troubled ? "farBehind" : view.status} aria-hidden="true" />
        <span className="st-row-text">
          <h1 id="ss-title" className="t-page-h1">
            {troubled ? t("The last sync had problems") : view.title}
          </h1>
          <p className="st-row-sub" role="status">
            {view.sub}
          </p>
        </span>
        <span className="st-row-actions">
          <Button size="sm" variant="primary" icon="arrows-clockwise" disabled={!view.sync_now_enabled} onClick={syncNow} {...(tv ? { "data-pad-start": "" } : {})}>
            {view.sync_now_label}
          </Button>
          <Button size="sm" variant="secondary" icon="plus" onClick={onPair}>
            {view.pair_label}
          </Button>
        </span>
      </header>
      {error && <p role="alert" className="st-row-sub">{error}</p>}
      {failed?.thrown && <p role="alert" className="st-row-sub">{failed.thrown}</p>}
      {problems && <p role="status" className="st-row-sub">{problems}</p>}
      {note && <p role="status" className="st-row-sub">{note}</p>}
      {shownFailures.length > 0 && (
        <ul className="ss-failures" aria-label={t("Sync problems")}>
          {shownFailures.map((f, i) => {
            const name = view.devices.find((d) => d.id === f.device)?.name ?? f.detail;
            return (
              <li key={i} className="ss-failure">
                <span className="ss-chip" data-tone={f.chip.tone === "late" ? "bad" : f.chip.tone}>
                  {f.chip.label}
                </span>
                <span className="st-row-text">
                  <span className="st-row-label">{name ? `${f.via_label} · ${name}` : f.via_label}</span>
                  <span className="st-row-sub">{f.text}</span>
                </span>
                {f.fix ? (
                  <Button size="sm" variant="secondary" icon={fix.icon(f)} onClick={() => fix.run(f)}>
                    {f.fix.label}
                  </Button>
                ) : (
                  <span />
                )}
              </li>
            );
          })}
        </ul>
      )}
      <SetupNote setup={setup} />
      {view.offline && <p className="st-row-sub">{view.offline}</p>}
      <div className="ss-grid">
      <Section head={{ id: "sync-ways", title: view.ways.heading, description: view.ways.sub }}>
      <DriveRow setup={setup} />
      {folder && (
        <>
          <div className="st-row">
            <span className="st-row-text">
              <span className="st-row-label">{folder.title}</span>
              <span className="st-row-sub">{folder.on ? folder.path : folder.status}</span>
            </span>
            <span className="st-row-actions">
              {folder.suggestion && (
                <button type="button" className="st-link" onClick={() => void apply(() => api.syncUseDetectedFolder())}>
                  {folder.suggestion.label}
                </button>
              )}
              <Button
                size="sm"
                variant="secondary"
                onClick={() =>
                  void api.pickSyncFolder().then(
                    () => load(),
                    (e) => setError(messageOf(e)),
                  )
                }
              >
                {folder.change_label}
              </Button>
              {folder.on && (
                <Button size="sm" variant="ghost" disabled={setup.busy} onClick={() => void setup.apply(() => api.clearSyncFolder()).then(() => load())}>
                  {t("Stop")}
                </Button>
              )}
            </span>
          </div>
          {folder.notice && (
            <p className="st-row-sub" role="alert">
              <strong>{folder.notice.title}</strong> {folder.notice.text}
            </p>
          )}
        </>
      )}
      <div className="st-row">
        <span className="st-row-text">
          <span className="st-row-label">{view.ways.network.title}</span>
          <span className="st-row-sub">{view.ways.network.sub}</span>
        </span>
        <Switch label={view.ways.network.title} checked={view.ways.network.on} onChange={(on) =>
            void apply(() => api.syncNetworkToggle(on))
          } />
      </div>
      <PeerRows setup={setup} />
      </Section>
      <Section head={{ id: "sync-advanced", title: view.advanced?.label ?? t("Advanced"), description: "" }}>
      {view.advanced && (
        <div className="st-row">
          <span className="st-row-sub">{view.advanced.code_line}</span>
          <Button size="sm" variant="secondary" icon="copy" onClick={copyCode}>
            {view.advanced.copy_label}
          </Button>
        </div>
      )}
      <KeyRows setup={setup} onKeyChanged={() => void load()} />
      </Section>
      </div>
    </section>
  );
}

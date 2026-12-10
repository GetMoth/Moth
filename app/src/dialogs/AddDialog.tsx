import { useEffect, useRef, useState } from "react";
import { useApi } from "../api";
import type { AddGameView } from "../bindings/AddGameView";
import type { AddTo } from "../bindings/AddTo";
import type { LocationKind } from "../bindings/LocationKind";
import type { PhoneFoundView } from "../bindings/PhoneFoundView";
import type { PickedLocation } from "../bindings/PickedLocation";
import { Button } from "../components/Button";
import { Dialog } from "../components/Dialog";
import { DialogError } from "../components/DialogError";
import { Icon } from "../components/Icon";
import { useToast } from "../components/toast-context";
import { useTvKeyboard } from "../pad/useTvKeyboard";
import { FoundSheet } from "../screens/library/PhoneFound";
import { useShell } from "../shell/context";
import { useLayout } from "../shell/layoutContext";
import { usePhonePlatform } from "../shell/usePhonePlatform";
import { useDebouncedValue } from "../shell/useDebouncedValue";
import { t } from "../i18n/t";
import { useSingleFlight } from "../shell/useSingleFlight";
import { messageOf, useUndoable } from "../shell/useUndoable";

function useAddView(query: string): AddGameView | null {
  const api = useApi();
  const toast = useToast();
  const [view, setView] = useState<AddGameView | null>(null);
  const issued = useRef(0);
  useEffect(() => {
    const id = ++issued.current;
    api.getAddGameView(query).then(
      (v) => id === issued.current && setView(v),
      (e: unknown) => id === issued.current && toast(messageOf(e)),
    );
  }, [api, toast, query]);
  return view;
}

/** The optional folder or program: Rust opens the dialog and keeps the path; the page holds only its label. */
function useLocation() {
  const api = useApi();
  const toast = useToast();
  const [picked, setPicked] = useState<PickedLocation | null>(null);
  useEffect(() => () => void api.clearGameLocation().catch(() => undefined), [api]);
  const pick = (kind: LocationKind) => {
    api.pickGameLocation(kind).then(
      (p) => p && setPicked(p),
      (e: unknown) => toast(messageOf(e)),
    );
  };
  const clear = () => {
    setPicked(null);
    void api.clearGameLocation().catch(() => undefined);
  };
  return { picked, pick, clear };
}

type ScanResult = { kind: "empty" | "no_access" } | { kind: "line"; line: string };

/** The scan row: on a phone it opens the "Games on this phone" sheet, elsewhere it runs the installed-games scan. */
function useScan() {
  const api = useApi();
  const toast = useToast();
  const shell = useShell();
  const { mobile } = useLayout();
  const onPhone = usePhonePlatform(mobile);
  const [status, setStatus] = useState<string | null>(null);
  const [scanning, setScanning] = useState(false);
  const [found, setFound] = useState<PhoneFoundView | null>(null);
  const [result, setResult] = useState<ScanResult | null>(null);
  useEffect(() => {
    let live = true;
    api.getGameFolders().then(
      (v) => live && setStatus(v.status),
      () => undefined,
    );
    return () => {
      live = false;
    };
  }, [api]);
  const showPhone = (v: PhoneFoundView) => {
    setFound(v.apps.length > 0 ? v : null);
    if (v.apps.length === 0) setResult({ kind: v.usage_access ? "empty" : "no_access" });
  };
  const scan = () => {
    setScanning(true);
    setResult(null);
    const run = onPhone
      ? api.getPhoneFound().then(showPhone)
      : api.scanInstalled().then((s) => {
          setResult({ kind: "line", line: s.line });
          shell.bumpRevision();
        });
    run.catch((e: unknown) => toast(messageOf(e))).finally(() => setScanning(false));
  };
  return { onPhone, status, scanning, found, result, scan, showPhone, closeFound: () => setFound(null) };
}

export function AddDialog({ query: initial = "", onClose }: { query?: string; onClose: () => void }) {
  const api = useApi();
  const undoable = useUndoable();
  const [query, setQuery] = useState(initial);
  const nameField = useRef<HTMLInputElement>(null);
  const kb = useTvKeyboard(nameField, t("Game name"));
  const view = useAddView(useDebouncedValue(query, 150));
  const location = useLocation();
  const scan = useScan();
  const name = view?.manual_name ?? null;
  const canAdd = name !== null && !view?.blocked && view?.query === query;

  const { busy, once } = useSingleFlight();
  const [failed, setFailed] = useState<string | null>(null);
  const add = (title: string, appid: string | null, to: AddTo) =>
    once(async () => {
      setFailed(null);
      const done = await undoable(() => (location.picked && to === "library" && !appid ? api.addManualGame(title, true) : api.addGame(title, appid, to)), undefined, setFailed);
      if (done) onClose();
    });

  if (scan.found) return <FoundSheet view={scan.found} onClose={scan.closeFound} onAdded={onClose} onView={scan.showPhone} />;
  const copy = view?.scan;
  const scanned = scan.result;
  const line = scanned?.kind === "line" ? scanned.line : scan.status;

  return (
    <Dialog
      title={view?.title ?? t("Add a game")}
      className="dg-add"
      onClose={onClose}
      dismissOnBackdrop={query === initial && !location.picked}
      actions={
        <>
          <Button variant="ghost" onClick={onClose}>{t("Cancel")}</Button>
          {view && <Button variant="secondary" disabled={!canAdd || busy} onClick={() => void add(name ?? "", null, "wishlist")}>{view.wishlist_label}</Button>}
          {view && <Button variant="primary" disabled={!canAdd || busy} onClick={() => void add(name ?? "", null, "library")}>{view.add_label}</Button>}
        </>
      }
    >
      <div className="dg-stack">
        {copy && (scanned?.kind === "empty" || scanned?.kind === "no_access" ? (
          <div className="dg-scan-empty" role="status">
            <Icon name={scanned.kind === "empty" ? "check" : "lock-simple"} size={20} />
            <span>
              <b>{scanned.kind === "empty" ? copy.empty_title : copy.no_access_title}</b>
              <span className="st-row-sub">{scanned.kind === "empty" ? copy.empty_sub : copy.no_access_sub}</span>
            </span>
            <Button size="sm" variant="secondary" disabled={scan.scanning} onClick={scan.scan}>
              {copy.again_label}
            </Button>
          </div>
        ) : (
          <button type="button" className="dg-scan" disabled={scan.scanning} onClick={scan.scan}>
            <span className="dg-scan-icon" aria-hidden="true">
              <Icon name="scan" size={18} />
            </span>
            <b>{scan.scanning ? copy.scanning_label : copy.label}</b>
            <span className="dg-scan-sub">{scan.onPhone ? copy.phone_sub : line ? `${copy.pc_sub} · ${line}` : copy.pc_sub}</span>
            <Icon name="caret-right" size={16} />
          </button>
        ))}
        {copy && <div className="dg-or">{copy.divider}</div>}
        {view && <span className="dg-add-body">{view.body}</span>}
        <input
          className="input"
          autoFocus={!scan.onPhone}
          data-no-autofocus={scan.onPhone || undefined}
          aria-label={t("Game name")}
          placeholder={view?.placeholder ?? t("Game name")}
          ref={nameField}
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          {...kb.props}
          onKeyDown={(e) => e.key === "Enter" && !e.nativeEvent.isComposing && e.keyCode !== 229 && canAdd && void add(name ?? "", null, "library")}
        />
        {kb.dialog}
        <DialogError message={failed} />
        {view?.blocked && <span className="dg-warn">{view.blocked}</span>}
        {view?.hits.map((h) => (
          <Button key={h.appid} variant="secondary" className="dg-hit" disabled={busy} onClick={() => void add(h.name, h.appid, "library")}>
            {h.label}
          </Button>
        ))}
        {view && (
          <div className="dg-location">
            <span className="st-row-sub">{view.location_hint}</span>
            {location.picked ? (
              <span className="dg-location-picked">
                {location.picked.label}
                <Button size="xs" variant="ghost" onClick={location.clear}>{view.clear_label}</Button>
              </span>
            ) : (
              <span className="dg-location-buttons">
                <Button size="sm" variant="secondary" icon="folder-open" onClick={() => location.pick("folder")}>{view.folder_label}</Button>
                <Button size="sm" variant="secondary" icon="file" onClick={() => location.pick("program")}>{view.program_label}</Button>
              </span>
            )}
          </div>
        )}
      </div>
    </Dialog>
  );
}

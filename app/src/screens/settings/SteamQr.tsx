import { useEffect, useRef, useState } from "react";
import { useApi } from "../../api";
import type { QrPicture } from "../../bindings/QrPicture";
import type { SteamConnectCopy } from "../../bindings/SteamConnectCopy";
import type { SteamQrCopy } from "../../bindings/SteamQrCopy";
import type { SteamQrView } from "../../bindings/SteamQrView";
import { Button } from "../../components/Button";
import { Icon } from "../../components/Icon";
import { useToast } from "../../components/toast-context";
import { messageOf } from "../../shell/useUndoable";
import { SteamDialog } from "./SteamDialog";

/** The code as an SVG. Dark on white whatever the theme: phone scanners need that contrast. */
function Code({ picture, label }: { picture: QrPicture; label: string }) {
  return (
    <svg className="sq-code" viewBox={`0 0 ${picture.size} ${picture.size}`} role="img" aria-label={label} shapeRendering="crispEdges">
      <rect width={picture.size} height={picture.size} fill="#fff" />
      <path d={picture.path} fill="#000" />
    </svg>
  );
}

/** The other ways to connect Steam, each shown only when the caller offers it. */
export type SteamOtherWays = { window?: () => void; key?: () => void };

export type SteamQrProps = {
  /** Steam is connected; `message` is Rust's toast. */
  onDone: (message: string) => void;
  onCancel: () => void;
  /** Starting failed before any code was shown (a wipe running, Steam turned off): Rust's words. */
  onError: (message: string) => void;
  others?: SteamOtherWays;
  /** Every view as it arrives, so a caller can keep the words for the other ways. */
  onView?: (view: SteamQrView) => void;
};

const ICON: Record<string, string> = { scanned: "device-mobile", expired: "clock-countdown", failed: "warning-circle" };

/**
 * Sign in to Steam with the Steam app (Nenad 2026-11-20): Rust asks Steam for a code, draws it and polls; this only shows
 * the picture and the words and asks again after `poll_ms`. New code / Try again start another. Leaving drops the sign-in.
 */
export function SteamQr({ onDone, onCancel, onError, others, onView }: SteamQrProps) {
  const api = useApi();
  const [view, setView] = useState<SteamQrView | null>(null);
  const [round, setRound] = useState(0);
  const latest = useRef({ onDone, onError, onView });
  useEffect(() => {
    latest.current = { onDone, onError, onView };
  });

  useEffect(() => {
    let live = true;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const show = (v: SteamQrView) => {
      if (!live) return;
      setView(v);
      latest.current.onView?.(v);
      if (v.phase === "done") latest.current.onDone(v.message ?? "");
      else if (v.poll_ms > 0) timer = setTimeout(() => void api.steamQrPoll().then(show, failed), v.poll_ms);
    };
    const failed = (e: unknown) => {
      if (live) latest.current.onError(messageOf(e));
    };
    api.steamQrStart().then(show, failed);
    return () => {
      live = false;
      if (timer) clearTimeout(timer);
      void api.steamQrCancel().catch(() => undefined);
    };
  }, [api, round]);

  if (!view) {
    return (
      <div className="sq" aria-busy="true">
        <span className="sq-frame" />
      </div>
    );
  }
  const { copy, phase } = view;
  const line = phase === "waiting" ? copy.hint : phase === "scanned" ? copy.scanned : phase === "expired" ? copy.expired : (view.message ?? "");
  const again = phase === "expired" ? copy.refresh : phase === "failed" ? copy.try_again : null;
  const links: [string, (() => void) | undefined][] = [
    [copy.use_window, others?.window],
    [copy.use_key, others?.key],
  ];
  return (
    <div className="sq" data-phase={phase}>
      <span className="sq-frame">{view.qr ? <Code picture={view.qr} label={copy.title} /> : <Icon name={ICON[phase] ?? "check-circle"} size={40} />}</span>
      <span className="sq-text">
        <span className="sq-title">{copy.title}</span>
        <span className="sq-line" role="status" aria-live="polite">
          {line}
        </span>
        <span className="sq-actions">
          {again && (
            <Button variant="secondary" size="sm" onClick={() => setRound((r) => r + 1)}>
              {again}
            </Button>
          )}
          <Button variant="ghost" size="sm" onClick={onCancel}>
            {copy.cancel}
          </Button>
        </span>
        {links.some(([, go]) => go) && (
          <span className="sq-other">
            <span className="sq-other-label">{copy.other_ways}</span>
            {links.map(
              ([label, go]) =>
                go && (
                  <button key={label} type="button" className="st-link" onClick={go}>
                    {label}
                  </button>
                ),
            )}
          </span>
        )}
      </span>
    </div>
  );
}

type WindowWords = { waiting: string; cancel: string; use_key?: string; warning?: string | null };

/** The Steam window, opened from Settings: waits for `onStoreConnected` like first run does. */
function SteamWindow({ words, onKey, onClose, onConnected }: { words: WindowWords; onKey?: () => void; onClose: () => void; onConnected: () => void }) {
  const api = useApi();
  const toast = useToast();
  const latest = useRef({ onClose, onConnected, toast });
  useEffect(() => {
    latest.current = { onClose, onConnected, toast };
  });
  useEffect(() => {
    let open = true;
    const off = api.onStoreConnected((r) => {
      if (r.store !== "steam" || !open) return;
      open = false;
      latest.current.toast(r.message);
      if (r.ok) latest.current.onConnected();
      latest.current.onClose();
    });
    api.steamLoginStart().catch((e: unknown) => {
      if (!open) return;
      open = false;
      latest.current.toast(messageOf(e));
      latest.current.onClose();
    });
    return () => {
      open = false;
      off();
      void api.steamLoginCancel().catch(() => undefined);
    };
  }, [api]);
  return (
    <div className="st-sync" role="status" data-ok="true">
      <Icon name="hourglass" size={22} />
      <span className="st-row-text">
        <span className="st-row-label">{words.waiting}</span>
        {words.warning && <span className="st-row-sub">{words.warning}</span>}
        {onKey && words.use_key && (
          <button type="button" className="st-link" onClick={onKey}>
            {words.use_key}
          </button>
        )}
      </span>
      <Button variant="ghost" onClick={onClose}>
        {words.cancel}
      </Button>
    </div>
  );
}

/**
 * Settings' Steam Connect and Reconnect when Rust offers more than the key: with `qr` (the row's flow is `steam_qr`) the QR
 * code comes first, the Steam window and the Web API key as the other ways; without it (`steam_window`) the Steam window
 * opens with the key as the other way and `copy.warning` under it. `keys` opens the key dialog straight away (Change key).
 * While both are off in Rust the row's flow is `steam_keys` and Settings opens the key dialog without this.
 */
export function SteamConnect({ keys, qr, copy, onClose, onConnected }: { keys: boolean; qr: boolean; copy: SteamConnectCopy | null; onClose: () => void; onConnected: () => void }) {
  const toast = useToast();
  const [mode, setMode] = useState<"qr" | "window" | "key">(keys ? "key" : qr ? "qr" : "window");
  const [qrCopy, setQrCopy] = useState<SteamQrCopy | null>(null);
  if (mode === "key") return <SteamDialog note={copy?.warning} onClose={onClose} onSaved={onConnected} />;
  if (mode === "window" && qrCopy) return <SteamWindow words={{ waiting: qrCopy.window_waiting, cancel: qrCopy.cancel }} onClose={onClose} onConnected={onConnected} />;
  if (mode === "window" && copy) return <SteamWindow words={copy} onKey={() => setMode("key")} onClose={onClose} onConnected={onConnected} />;
  if (mode !== "qr") return null;
  return (
    <div className="st-sync st-steam-qr" data-ok="true">
      <SteamQr
        onView={(v) => setQrCopy(v.copy)}
        onDone={(message) => {
          toast(message);
          onConnected();
          onClose();
        }}
        onCancel={onClose}
        onError={(message) => {
          toast(message);
          onClose();
        }}
        others={{ window: () => setMode("window"), key: () => setMode("key") }}
      />
    </div>
  );
}

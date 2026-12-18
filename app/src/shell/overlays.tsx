import "../styles/overlay-dialogs.css";
import "../styles/settings.css";
import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { useApi } from "../api";
import type { PermissionRequest } from "../api/MothApi";
import type { PermissionView } from "../bindings/PermissionView";
import { useToast } from "../components/toast-context";
import { Deferred } from "./Deferred";
import { lazyNamed } from "./lazyLoad";
import { useShell } from "./context";
import { PartBoundary } from "./ScreenBoundary";
import { useFirstRunGate } from "./firstRunGate";
import { OverlayContext, type Overlays } from "./overlayContext";
import { t } from "../i18n/t";
import { messageOf } from "./useUndoable";

const FirstRun = lazyNamed(() => import("../screens/firstrun/FirstRun"), "FirstRun");
const CountDialog = lazyNamed(() => import("../dialogs/CountDialog"), "CountDialog");
const PermissionDialog = lazyNamed(() => import("../dialogs/PermissionDialog"), "PermissionDialog");
const PublicPageDialog = lazyNamed(() => import("../dialogs/PublicPageDialog"), "PublicPageDialog");
const RewindsDialog = lazyNamed(() => import("../dialogs/RewindsDialog"), "RewindsDialog");
const TypeLengthsDialog = lazyNamed(() => import("../dialogs/TypeLengthsDialog"), "TypeLengthsDialog");

type Open = { kind: "public" } | { kind: "rewinds" } | { kind: "lengths" } | { kind: "count" } | null;
type Ask = { view: PermissionView; done: () => void };

export function OverlayProvider({ children, firstRunDue = false }: { children: ReactNode; firstRunDue?: boolean }) {
  const api = useApi();
  const toast = useToast();
  const { bumpRevision, revision } = useShell();
  const gate = useFirstRunGate();
  const [open, setOpen] = useState<Open>(null);
  const [ask, setAsk] = useState<Ask | null>(null);
  const [firstRun, setFirstRun] = useState(firstRunDue);
  const finishedHere = useRef(false);
  const countLooked = useRef(false);
  const asked = useRef(false);
  const declined = useRef<string | null>(null);
  /** Rust's line while notifications are not allowed this session; every reminder saved meanwhile says it. */
  const refused = useRef<string | null>(null);
  const allowed = useRef(false);
  const pendingDone = useRef<(() => void) | null>(null);
  const takeDeclinedNote = useCallback(() => {
    const note = declined.current;
    declined.current = null;
    return note;
  }, []);
  const close = useCallback(() => setOpen(null), []);

  const ensureNotifications = useCallback(
    async (request: PermissionRequest) => {
      if (asked.current && request.kind !== "settings") {
        declined.current = refused.current;
        return;
      }
      try {
        const view = await api.getPermissionView(request);
        if (!view.should_ask) return;
        asked.current = true;
        allowed.current = false;
        pendingDone.current?.();
        await new Promise<void>((done) => {
          pendingDone.current = done;
          setAsk({ view, done });
        });
        refused.current = allowed.current ? null : view.declined_note;
        declined.current = request.kind === "settings" ? null : refused.current;
      } catch (e) {
        toast(messageOf(e));
      }
    },
    [api, toast],
  );

  const answer = (allow: boolean) => {
    const current = ask;
    setAsk(null);
    if (!current) return;
    if (!allow) return current.done();
    api.answerNotificationPermission().then(
      (a) => {
        allowed.current = a.state === "granted";
        if (a.toast) toast(a.toast);
        bumpRevision();
      },
      (e: unknown) => toast(messageOf(e)),
    ).finally(current.done);
  };

  const leaveFirstRun = useCallback(() => setFirstRun(false), []);
  const { setActive } = gate;
  useEffect(() => setActive(firstRun), [firstRun, setActive]);

  /** Undo on the landing toast puts setup back: once first run has finished here, every data change asks Rust whether it is due again. */
  useEffect(() => {
    if (firstRun || !finishedHere.current) return undefined;
    let live = true;
    api.getShellPrefs().then(
      (p) => live && p.first_run_due && setFirstRun(true),
      () => undefined,
    );
    return () => {
      live = false;
    };
  }, [api, firstRun, revision]);

  useEffect(() => {
    if (firstRun || countLooked.current) return undefined;
    let live = true;
    api.getUpdateView?.().then(
      (v) => {
        if (!live) return;
        countLooked.current = true;
        if (!v.count_note_seen && v.count_me) setOpen((o) => o ?? { kind: "count" });
      },
      () => undefined,
    );
    return () => {
      live = false;
    };
  }, [api, firstRun]);

  const answerCount = useCallback(
    (on: boolean) => {
      setOpen((o) => (o?.kind === "count" ? null : o));
      void api.answerCount(on).then(
        () => {
          if (!on) toast(t("Left out of the count."));
          bumpRevision();
        },
        (e: unknown) => toast(messageOf(e)),
      );
    },
    [api, bumpRevision, toast],
  );

  const replaySetup = useCallback(
    () => api.replaySetup().then(() => setFirstRun(true), (e: unknown) => toast(messageOf(e))),
    [api, toast],
  );

  const value = useMemo<Overlays>(
    () => ({ replaySetup, openSupport: () => void api.openSupportLink().catch((e: unknown) => toast(messageOf(e))), openPublicPage: () => setOpen({ kind: "public" }), openRewinds: () => setOpen({ kind: "rewinds" }), openTypeLengths: () => setOpen({ kind: "lengths" }), openCount: () => setOpen({ kind: "count" }), ensureNotifications, takeDeclinedNote }),
    [ensureNotifications, takeDeclinedNote, replaySetup, api, toast],
  );

  return (
    <OverlayContext.Provider value={value}>
      {children}
      <PartBoundary api={api} part="first run" onFail={leaveFirstRun} resetKey={firstRun}>
        <Deferred>
          {firstRun && <FirstRun onDone={() => { finishedHere.current = true; setFirstRun(false); bumpRevision(); }} />}
        </Deferred>
      </PartBoundary>
      <Deferred>
        <PartBoundary api={api} part="public page" onFail={close} resetKey={open}>
          {open?.kind === "public" && <PublicPageDialog onClose={close} />}
        </PartBoundary>
        <PartBoundary api={api} part="rewinds" onFail={close} resetKey={open}>
          {open?.kind === "rewinds" && <RewindsDialog onClose={close} />}
        </PartBoundary>
        <PartBoundary api={api} part="lengths" onFail={close} resetKey={open}>
          {open?.kind === "lengths" && <TypeLengthsDialog onClose={close} />}
        </PartBoundary>
        <PartBoundary api={api} part="user count" onFail={close} resetKey={open}>
          {open?.kind === "count" && <CountDialog onAnswer={answerCount} onClose={close} />}
        </PartBoundary>
        <PartBoundary api={api} part="permission" onFail={() => answer(false)} resetKey={ask}>
          {ask && <PermissionDialog view={ask.view} onAllow={() => answer(true)} onLater={() => answer(false)} />}
        </PartBoundary>
      </Deferred>
    </OverlayContext.Provider>
  );
}

import { useCallback, useEffect, useRef, useState } from "react";
import { useApi } from "../../api";
import type { PairingView } from "../../bindings/PairingView";
import { Button } from "../../components/Button";
import { Dialog } from "../../components/Dialog";
import { Icon } from "../../components/Icon";
import { Input } from "../../components/Input";
import { LAYER_RANK } from "../../pad/promptRegistry";
import { promptsFor, type PromptScreen } from "../../pad/prompts";
import { usePadAction } from "../../pad/usePadAction";
import { usePrompts } from "../../pad/usePrompts";
import { useDisplay } from "../../shell/display";
import { messageOf } from "../../shell/useUndoable";
import { DeviceCard, Keypad, Qr } from "./PairParts";
import { useLayout } from "../../shell/layoutContext";
import { usePhone, usePhonePlatform, useWindowNarrow } from "../../shell/usePhonePlatform";
import "../../styles/pairing.css";
import { t } from "../../i18n/t";

type Local = "none" | "typed" | "camera" | "denied" | "address";
type Mode = "network" | "folder";

const POLL_MS = 900;
const LOST_AFTER = 3;
const CODE_CHARS = /[^0-9A-Za-z]/g;

/** What each button of a step does; the words are Rust's. */
function actions(step: PairingView["step"]): { primary: string | null; secondary: string | null } {
  switch (step) {
    case "expired":
    case "dropped":
      return { primary: "new_code", secondary: "cancel" };
    case "showing":
    case "connecting":
      return { primary: null, secondary: "cancel" };
    case "merge":
      return { primary: "combine", secondary: "cancel" };
    case "paired":
    case "already_paired":
    case "cancelled":
      return { primary: "done", secondary: null };
    case "wrong":
      return { primary: "typed", secondary: "back" };
    case "unreachable":
      return { primary: "retry", secondary: "folder" };
    case "self_scan":
      return { primary: null, secondary: "back_to_code" };
    default:
      return { primary: null, secondary: null };
  }
}

/** The dev fixture's `?scene=pair-camera|pair-denied|pair-typed` opens the joining side on that screen. */
function startScreen(platform: string): Local {
  const scene = platform === "fixture" && typeof location !== "undefined" ? new URLSearchParams(location.search).get("scene") : null;
  return scene === "pair-camera" ? "camera" : scene === "pair-denied" ? "denied" : scene === "pair-typed" ? "typed" : "none";
}

function PairPrompts({ screen, onNewCode }: { screen: PromptScreen; onNewCode?: () => void }) {
  usePrompts("pair", promptsFor(screen), LAYER_RANK + 1);
  usePadAction("pad-y", () => (onNewCode ? (onNewCode(), true) : false), { enabled: !!onNewCode, overLayers: true });
  return null;
}

const PROVIDERS: Array<[RegExp, string]> = [
  [/dropbox/i, "Dropbox"],
  [/onedrive/i, "OneDrive"],
  [/google ?drive|my ?drive/i, "Google Drive"],
  [/nextcloud/i, "Nextcloud"],
  [/syncthing/i, "Syncthing"],
  [/pcloud/i, "pCloud"],
  [/mega/i, "MEGA"],
];

/** "Dropbox › Moth" for ~/Dropbox/Moth, and the service keeping it in step when its name is in the path. */
function folderLabel(path: string): { name: string; by: string | null } {
  const parts = path.split(/[\\/]+/).filter(Boolean);
  const by = PROVIDERS.find(([re]) => re.test(path))?.[1] ?? null;
  return { name: parts.slice(-2).join(" › ") || path, by };
}

function FolderRow({ path, onChange }: { path: string; onChange?: () => void }) {
  const { name, by } = folderLabel(path);
  return (
    <div className="pair-folder">
      <Icon name="folder-simple" size={20} />
      <span>
        <strong title={path}>
          {name}
          <span className="m-sr-only"> ({path})</span>
        </strong>
        {by && <small>{t("Kept in step by {}", by)}</small>}
      </span>
      {onChange && (
        <Button variant="secondary" size="sm" aria-label={t("Change folder")} onClick={onChange}>
          {t("Change")}
        </Button>
      )}
    </div>
  );
}

export type PairFlowProps = {
  /** `resume` picks up a pairing session already open (the phone's first run shows its code inline, then hands over here). */
  start?: "choose" | "show" | "resume";
  /** Opens the joining side straight on the camera or the typed code (the phone's first run, step 1). */
  join?: "camera" | "typed";
  /** `folder`: pair two PCs or Decks through the shared sync folder, by a typed code (no QR, no network). */
  mode?: Mode;
  onClose: () => void;
  onPaired?: () => void;
};

/** The pairing flow of v22 request 03: one dialog on the desktop, full screen on a phone, the keypad on the Deck and a big code on a TV. */
export function PairFlow({ start = "choose", join: opensOn, mode: startMode = "network", onClose, onPaired }: PairFlowProps) {
  const api = useApi();
  const { tv, deck } = useDisplay();
  const shellLayout = useLayout();
  const narrow = useWindowNarrow();
  const phone = usePhone({ mobile: shellLayout.mobile || narrow });
  const phoneBuild = usePhonePlatform(false);
  const [view, setView] = useState<PairingView | null>(null);
  const [local, setLocal] = useState<Local>(() => (opensOn === "typed" ? "typed" : startScreen(api.platform)));
  const [typed, setTyped] = useState("");
  const [address, setAddress] = useState("");
  const [opening, setOpening] = useState(0);
  const [error, setError] = useState<string | null>(null);
  const [offWifi, setOffWifi] = useState(false);
  const closed = useRef(false);
  const activeStep = useRef<PairingView["step"] | null>(null);
  const gen = useRef(0);
  const polling = useRef(false);
  const misses = useRef(0);
  const [lost, setLost] = useState(false);
  const [mode, setMode] = useState<Mode>(startMode);
  const modeRef = useRef(mode);
  useEffect(() => {
    modeRef.current = mode;
  }, [mode]);
  const [folder, setFolder] = useState<string | null>(null);
  const lastCode = useRef("");
  const switching = useRef(false);
  const folderMode = mode === "folder";

  const ends = useRef({ onClose, onPaired });
  useEffect(() => {
    ends.current = { onClose, onPaired };
  });

  const close = useCallback(() => {
    if (closed.current) return;
    closed.current = true;
    const step = activeStep.current;
    if (step === "paired" || step === "already_paired") ends.current.onPaired?.();
    ends.current.onClose();
  }, []);

  const take = useCallback(
    (next: PairingView | null) => {
      gen.current += 1;
      if (next === null) {
        close();
        activeStep.current = null;
      } else {
        activeStep.current = next.step;
        setView(next);
      }
    },
    [close],
  );
  const fail = (e: unknown) => setError(messageOf(e));

  const show = () => (folderMode ? api.folderPairingShow() : api.pairingOpen("show"));
  const status = useCallback(() => (modeRef.current === "folder" ? api.folderPairingStatus() : api.pairingStatus()), [api]);
  const folderAct = (action: string): Promise<PairingView | null> => {
    if (action === "cancel" || action === "done") return api.folderPairingCancel();
    if (action === "new_code" || action === "back_to_code") return api.folderPairingShow();
    if (action === "retry" && lastCode.current) return api.folderPairingJoin(lastCode.current);
    return api.folderPairingOpen();
  };
  /** Picks the shared folder; resolves whether one is set afterwards and whether it changed. */
  const pickFolder = async () => {
    const before = (await api.getSyncView()).folder;
    const after = (await api.pickSyncFolder()).folder;
    setFolder(after);
    return { set: !!after, changed: after !== before };
  };

  useEffect(() => {
    let live = true;
    const begin = async (): Promise<PairingView | null> => {
      if (startMode !== "folder") return start === "resume" ? api.pairingStatus() : api.pairingOpen(start);
      let path = (await api.getSyncView()).folder;
      if (!path) path = (await api.pickSyncFolder()).folder;
      if (live) setFolder(path);
      if (!path) return null;
      return start === "resume" ? api.folderPairingStatus() : start === "show" ? api.folderPairingShow() : api.folderPairingOpen();
    };
    begin().then((v) => live && take(v), (e: unknown) => live && (setError(messageOf(e)), undefined));
    return () => {
      live = false;
    };
  }, [api, start, startMode, take, opening]);

  useEffect(() => {
    if (startMode === "folder") return;
    let live = true;
    api.pairingOnWifi().then(
      (on) => live && setOffWifi(!on),
      () => {},
    );
    return () => {
      live = false;
    };
  }, [api, startMode]);

  useEffect(
    () => () => {
      const step = activeStep.current;
      if (step === null || step === "paired" || step === "already_paired") return;
      void (modeRef.current === "folder" ? api.folderPairingCancel() : api.pairingAct("cancel")).catch(() => {});
    },
    [api],
  );

  useEffect(() => {
    if (!view) return;
    const timer = setInterval(() => {
      if (polling.current || switching.current) return;
      polling.current = true;
      const at = gen.current;
      status().then(
        (v) => {
          misses.current = 0;
          setLost(false);
          if (gen.current === at && !switching.current) take(v);
        },
        () => {
          misses.current += 1;
          if (misses.current >= LOST_AFTER) setLost(true);
        },
      ).finally(() => {
        polling.current = false;
      });
    }, POLL_MS);
    return () => clearInterval(timer);
  }, [api, view === null, take, status]); // eslint-disable-line react-hooks/exhaustive-deps

  const loaded = view !== null;
  useEffect(() => {
    if (!tv || !loaded) return;
    const at = document.activeElement;
    if (at instanceof HTMLElement && at.closest(".pair-dialog") && !at.matches(".dialog-head *, .pair-dialog")) return;
    document.querySelector<HTMLElement>(".pair-dialog .pair-choice, .pair-dialog .dialog-actions .btn-primary")?.focus();
  }, [tv, loaded]);

  const act = (action: string) => {
    if (lost && action === "cancel") return close();
    setError(null);
    if (action.startsWith("address:")) {
      api.pairingAct(action).then((v) => {
        setLocal("none");
        setAddress("");
        take(v);
      }, fail);
      return;
    }
    setLocal("none");
    if (action === "typed") {
      setLocal("typed");
      return;
    }
    if (action === "address") {
      setLocal("address");
      return;
    }
    if (action === "folder") {
      void (async () => {
        const picked = await pickFolder();
        if (!picked.set || (folderMode && !picked.changed)) return;
        switching.current = true;
        gen.current += 1;
        try {
          const next = await api.folderPairingOpen();
          if (!folderMode) {
            modeRef.current = "folder";
            setMode("folder");
            setOffWifi(false);
            void api.pairingAct("cancel").catch(() => {});
          }
          lastCode.current = "";
          take(next);
        } finally {
          switching.current = false;
        }
      })().catch(fail);
      return;
    }
    if (folderMode) {
      if (action === "back") lastCode.current = "";
      folderAct(action).then(take, fail);
      return;
    }
    api.pairingAct(action).then(take, fail);
  };

  const changeFolder = () =>
    void pickFolder().then(async (picked) => {
      if (picked.changed && view?.step === "choose") take(await api.folderPairingOpen());
    }, fail);

  const join = (text: string) => {
    setError(null);
    setLocal("none");
    if (folderMode) lastCode.current = text;
    (folderMode ? api.folderPairingJoin(text) : api.pairingJoin(text)).then((v) => {
      setTyped("");
      take(v);
    }, fail);
  };

  const scan = useCallback(() => {
    setLocal("camera");
    api.scanPairingCode().then(
      (r) => {
        if (!r.available) setLocal("typed");
        else if (r.denied) setLocal("denied");
        else if (r.text) join(r.text);
      },
      fail,
    );
  }, [api]); // eslint-disable-line react-hooks/exhaustive-deps

  const enter = () => {
    setError(null);
    if (phone && !folderMode) scan();
    else setLocal("typed");
  };

  const scanned = useRef(false);
  const ready = view !== null;
  useEffect(() => {
    if (opensOn !== "camera" || !ready || scanned.current) return;
    scanned.current = true;
    scan();
  }, [opensOn, ready, scan]);

  if (!view) {
    const again = error ? (
      <Button
        variant="primary"
        onClick={() => {
          setError(null);
          setOpening((n) => n + 1);
        }}
      >
        {t("Try again")}
      </Button>
    ) : undefined;
    return (
      <Dialog title={t("Pair another device")} onClose={close} className="pair-dialog" closeLabel={t("Close")} actions={again}>
        {error ? (
          <span role="alert" className="au-error">
            <Icon name="warning-circle" />
            {error}
          </span>
        ) : (
          <p className="pair-body">&nbsp;</p>
        )}
      </Dialog>
    );
  }

  const copy = view.copy;
  const { primary, secondary: shownSecondary } = actions(view.step);
  const secondary = view.step === "unreachable" && phoneBuild ? null : shownSecondary;
  const typing = view.step === "unreachable" && local === "address";
  const joining = view.step === "choose" ? local : view.step === "wrong" ? (local === "typed" ? "typed" : "none") : "none";
  const layout = tv && !deck ? "tv" : deck ? "deck" : phone ? "phone" : "desktop";
  const full = typed.replace(CODE_CHARS, "").toUpperCase();

  let body;
  let buttons;
  if (offWifi) {
    body = <p className="pair-body">{copy.no_wifi_body}</p>;
    buttons = (
      <>
        <Button variant="secondary" onClick={() => setOffWifi(false)}>
          {copy.try_anyway}
        </Button>
        <Button variant="primary" onClick={() => void api.openWifiSettings().catch(fail)}>
          {copy.open_wifi}
        </Button>
      </>
    );
  } else if (typing) {
    body = (
      <>
        <p className="pair-body">{copy.address_body}</p>
        <form
          className="pair-form"
          onSubmit={(e) => {
            e.preventDefault();
            if (address.trim()) act(`address:${address.trim()}`);
          }}
        >
          <Input label={copy.address_label} value={address} autoComplete="off" spellCheck={false} inputMode="decimal" maxLength={21} className="pair-input" placeholder="192.168.1.20" onChange={(e) => setAddress(e.target.value)} />
        </form>
      </>
    );
    buttons = (
      <>
        <Button variant="ghost" onClick={() => setLocal("none")}>
          {copy.back}
        </Button>
        <Button variant="primary" disabled={!address.trim()} onClick={() => act(`address:${address.trim()}`)}>
          {copy.address_try}
        </Button>
      </>
    );
  } else if (joining === "camera") {
    body = (
      <>
        <p className="pair-body">{copy.scan_body}</p>
        <div className="pair-viewfinder" data-testid="pair-camera" aria-hidden="true">
          <Icon name="camera" size={40} />
        </div>
      </>
    );
    buttons = (
      <>
        <Button variant="ghost" onClick={() => setLocal("none")}>
          {copy.back}
        </Button>
        <Button variant="secondary" onClick={() => setLocal("typed")}>
          {copy.scan_to_typed}
        </Button>
      </>
    );
  } else if (joining === "denied") {
    body = <p className="pair-body">{copy.denied_body}</p>;
    buttons = (
      <>
        <Button variant="secondary" onClick={() => setLocal("typed")}>
          {copy.scan_to_typed}
        </Button>
        <Button variant="primary" onClick={scan}>
          {copy.scan_again}
        </Button>
      </>
    );
  } else if (joining === "typed") {
    body = (
      <>
        <p className="pair-body">{view.step === "wrong" ? view.body : copy.joining_body}</p>
        {deck ? (
          <Keypad copy={copy} value={full} onChange={setTyped} onJoin={() => join(full)} />
        ) : (
          <form
            className="pair-form"
            onSubmit={(e) => {
              e.preventDefault();
              if (full.length === 8) join(full);
            }}
          >
            <Input label={folderMode ? t("Code") : copy.typed_title} placeholder={folderMode ? "XXXX-XXXX" : undefined} value={typed} autoComplete="off" autoCapitalize="characters" spellCheck={false} maxLength={9} className="pair-input" onChange={(e) => setTyped(e.target.value)} />
          </form>
        )}
      </>
    );
    buttons = (
      <>
        <Button variant="ghost" onClick={() => (view.step === "wrong" ? act("back") : setLocal("none"))}>
          {copy.back}
        </Button>
        <Button variant="primary" disabled={full.length !== 8} onClick={() => join(full)}>
          {copy.join}
        </Button>
      </>
    );
  } else if (view.step === "choose") {
    body = (
      <>
        <p className="pair-body">{folderMode ? t("One device shows a code, the other types it.") : view.body}</p>
        <div className="pair-choices">
          <button type="button" className="pair-choice" onClick={() => show().then(take, fail)}>
            <Icon name={folderMode ? "monitor" : "qr-code"} size={24} />
            <span>
              <strong>{copy.show.title}</strong>
              <small>{folderMode ? t("Then type it on the other one") : copy.show.sub}</small>
            </span>
          </button>
          <button type="button" className="pair-choice" onClick={enter}>
            <Icon name={phone && !folderMode ? "camera" : "keyboard"} size={24} />
            <span>
              <strong>{copy.enter.title}</strong>
              <small>{copy.enter.sub}</small>
            </span>
          </button>
        </div>
      </>
    );
    buttons = (
      <Button variant="ghost" onClick={close}>
        {copy.cancel}
      </Button>
    );
  } else {
    body = <StepBody view={view} layout={layout} folder={folderMode} />;
    const label = (action: string | null, text: string | null) =>
      action && text ? (
        <Button key={action} variant={action === primary ? "primary" : "ghost"} disabled={action === "combine" && !!view.merge?.waiting} onClick={() => act(action)}>
          {text}
        </Button>
      ) : null;
    buttons = (
      <>
        {label(secondary, view.secondary)}
        {view.step === "unreachable" && !folderMode && (
          <Button key="address" variant="ghost" onClick={() => act("address")}>
            {copy.address_open}
          </Button>
        )}
        {label(primary, view.primary)}
      </>
    );
  }

  const screen: PromptScreen = offWifi ? "pair-step" : joining === "typed" ? (deck ? "pair-keypad" : "pair-step") : joining !== "none" ? "pair-step" : view.step === "choose" ? "pair-choose" : view.step === "showing" ? "pair-showing" : "pair-step";
  const title = offWifi ? copy.no_wifi_title : typing ? copy.address_title : joining === "camera" ? copy.scan_title : joining === "denied" ? copy.denied_title : joining === "typed" ? (folderMode ? t("Sync through a folder") : copy.typed_title) : folderMode && (view.step === "wrong" || view.step === "unreachable" || view.step === "expired") ? t("Sync through a folder") : view.title;
  const folderRow = folderMode && folder && (view.step === "choose" || view.step === "showing" || view.step === "paired" || view.step === "wrong" || view.step === "unreachable" || joining === "typed");
  return (
    <Dialog title={title} onClose={() => (lost ? close() : view.step === "paired" || view.step === "already_paired" ? act("done") : view.step === "choose" ? close() : act("cancel"))} className="pair-dialog" closeLabel={t("Close")} actions={buttons} dismissOnBackdrop={false}>
      <div className="pair" data-layout={layout} data-step={view.step}>
        <PairPrompts screen={screen} onNewCode={view.step === "showing" ? () => void show().then(take, fail) : undefined} />
        {folderRow && <FolderRow path={folder} onChange={view.step === "choose" ? changeFolder : undefined} />}
        {body}
        {lost && !error && (
          <span role="alert" className="au-error">
            <Icon name="warning-circle" />
            {t("Pairing stopped answering.")}
          </span>
        )}
        {error && (
          <span role="alert" className="au-error">
            <Icon name="warning-circle" />
            {error}
          </span>
        )}
      </div>
    </Dialog>
  );
}

const focusOnMount = (el: HTMLElement | null) => el?.focus();

function StepBody({ view, layout, folder }: { view: PairingView; layout: string; folder: boolean }) {
  const { copy } = view;
  const [address, setAddress] = useState(false);
  switch (view.step) {
    case "showing":
      return (
        <>
          {folder ? (
            <ol className="pair-steps">
              <li>{t("On your other PC or Deck, open Settings and choose “{}”.", t("Sync through a folder"))}</li>
              <li>{t("Pick this same folder.")}</li>
              <li>{t("Choose “{}” and type the code below.", copy.enter.title)}</li>
            </ol>
          ) : (
            <p className="pair-body">{view.body}</p>
          )}
          <div className="pair-show">
            {view.qr && <Qr text={view.qr} size={layout === "tv" ? 320 : 208} />}
            <div className="pair-show-text">
              {layout === "tv" && !folder && <span className="pair-or">{copy.or_type}</span>}
              <code className="pair-code" data-testid="pair-code" aria-label={t("Pairing code")}>
                {view.code}
              </code>
              {view.expires_line &&
                (folder ? (
                  <span className="pair-expires-row">
                    <span className="pair-expires" role="timer">
                      {view.expires_line}
                    </span>
                    {(layout === "tv" || layout === "deck") && <Waiting text={view.body} inline />}
                  </span>
                ) : (
                  <span className="pair-expires" role="timer">
                    {view.expires_line}
                  </span>
                ))}
              {folder && layout !== "tv" && layout !== "deck" && <Waiting text={view.body} />}
              {view.address_line &&
                (address ? (
                  <span className="pair-address" tabIndex={-1} ref={focusOnMount}>
                    {view.address_line}
                  </span>
                ) : (
                  <Button variant="ghost" onClick={() => setAddress(true)}>
                    {copy.address_show}
                  </Button>
                ))}
            </div>
          </div>
        </>
      );
    case "expired":
      return (
        <>
          <Icon name="timer" size={36} />
          {view.body && <p className="pair-body">{view.body}</p>}
        </>
      );
    case "connecting":
      return (
        <>
          <div className="pair-devices">
            <DeviceCard card={view.this_device} />
            <span className="pair-link" aria-hidden="true">
              <Icon name="arrows-left-right" size={22} />
            </span>
            {view.other_device && <DeviceCard card={view.other_device} />}
          </div>
          <p className="pair-body" role="status">
            {view.body}
          </p>
        </>
      );
    case "merge":
      return view.merge ? (
        <>
          <div className="pair-numbers">
            <div>
              <span className="pair-count" data-testid="pair-mine">
                {view.merge.mine_count}
              </span>
              <span className="pair-count-label">{view.merge.mine_label}</span>
            </div>
            <Icon name="plus" size={20} />
            <div>
              <span className="pair-count" data-testid="pair-theirs">
                {view.merge.theirs_count}
              </span>
              <span className="pair-count-label">{view.merge.theirs_label}</span>
            </div>
          </div>
          <p className="pair-body">{view.merge.sentence}</p>
          <p className="pair-body pair-quiet">{view.merge.what_it_means}</p>
          {view.merge.waiting && (
            <p className="pair-body" role="status">
              {view.merge.waiting}
            </p>
          )}
        </>
      ) : null;
    case "paired":
      return (
        <>
          <Icon name="check-circle" size={36} />
          <p className="pair-body">{view.body}</p>
        </>
      );
    case "self_scan":
      return <p className="pair-body">{view.body}</p>;
    default:
      return <p className="pair-body">{view.body}</p>;
  }
}

function Waiting({ text, inline = false }: { text: string; inline?: boolean }) {
  return (
    <span className={inline ? "pair-waiting pair-waiting-inline" : "pair-waiting"} role="status">
      <span className="pair-waiting-dot" aria-hidden="true" />
      {text}
    </span>
  );
}

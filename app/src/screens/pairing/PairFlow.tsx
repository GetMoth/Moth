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

export type PairFlowProps = {
  /** `resume` picks up a pairing session already open (the phone's first run shows its code inline, then hands over here). */
  start?: "choose" | "show" | "resume";
  /** Opens the joining side straight on the camera or the typed code (the phone's first run, step 1). */
  join?: "camera" | "typed";
  onClose: () => void;
  onPaired?: () => void;
};

/** The pairing flow of v22 request 03: one dialog on the desktop, full screen on a phone, the keypad on the Deck and a big code on a TV. */
export function PairFlow({ start = "choose", join: opensOn, onClose, onPaired }: PairFlowProps) {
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

  useEffect(() => {
    let live = true;
    (start === "resume" ? api.pairingStatus() : api.pairingOpen(start)).then((v) => live && take(v), (e: unknown) => live && (setError(messageOf(e)), undefined));
    return () => {
      live = false;
    };
  }, [api, start, take, opening]);

  useEffect(() => {
    let live = true;
    api.pairingOnWifi().then(
      (on) => live && setOffWifi(!on),
      () => {},
    );
    return () => {
      live = false;
    };
  }, [api]);

  useEffect(
    () => () => {
      const step = activeStep.current;
      if (step !== null && step !== "paired" && step !== "already_paired") void api.pairingAct("cancel").catch(() => {});
    },
    [api],
  );

  useEffect(() => {
    if (!view) return;
    const timer = setInterval(() => {
      if (polling.current) return;
      polling.current = true;
      const at = gen.current;
      api.pairingStatus().then(
        (v) => {
          misses.current = 0;
          setLost(false);
          if (gen.current === at) take(v);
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
  }, [api, view === null, take]); // eslint-disable-line react-hooks/exhaustive-deps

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
        const before = (await api.getSyncView()).folder;
        const after = (await api.pickSyncFolder()).folder;
        if (after === before) return;
        await api.pairingAct("cancel");
        close();
      })().catch(fail);
      return;
    }
    api.pairingAct(action).then(take, fail);
  };

  const join = (text: string) => {
    setError(null);
    setLocal("none");
    api.pairingJoin(text).then((v) => {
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
    if (phone) scan();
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
            <Input label={copy.typed_title} value={typed} autoComplete="off" autoCapitalize="characters" spellCheck={false} maxLength={9} className="pair-input" onChange={(e) => setTyped(e.target.value)} />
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
        <p className="pair-body">{view.body}</p>
        <div className="pair-choices">
          <button type="button" className="pair-choice" onClick={() => api.pairingOpen("show").then(take, fail)}>
            <Icon name="qr-code" size={24} />
            <span>
              <strong>{copy.show.title}</strong>
              <small>{copy.show.sub}</small>
            </span>
          </button>
          <button type="button" className="pair-choice" onClick={enter}>
            <Icon name={phone ? "camera" : "keyboard"} size={24} />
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
    body = <StepBody view={view} layout={layout} />;
    const label = (action: string | null, text: string | null) =>
      action && text ? (
        <Button key={action} variant={action === primary ? "primary" : "ghost"} disabled={action === "combine" && !!view.merge?.waiting} onClick={() => act(action)}>
          {text}
        </Button>
      ) : null;
    buttons = (
      <>
        {label(secondary, view.secondary)}
        {view.step === "unreachable" && (
          <Button key="address" variant="ghost" onClick={() => act("address")}>
            {copy.address_open}
          </Button>
        )}
        {label(primary, view.primary)}
      </>
    );
  }

  const screen: PromptScreen = offWifi ? "pair-step" : joining === "typed" ? (deck ? "pair-keypad" : "pair-step") : joining !== "none" ? "pair-step" : view.step === "choose" ? "pair-choose" : view.step === "showing" ? "pair-showing" : "pair-step";
  const title = offWifi ? copy.no_wifi_title : typing ? copy.address_title : joining === "camera" ? copy.scan_title : joining === "denied" ? copy.denied_title : joining === "typed" ? copy.typed_title : view.title;
  return (
    <Dialog title={title} onClose={() => (lost ? close() : view.step === "paired" || view.step === "already_paired" ? act("done") : view.step === "choose" ? close() : act("cancel"))} className="pair-dialog" closeLabel={t("Close")} actions={buttons} dismissOnBackdrop={false}>
      <div className="pair" data-layout={layout} data-step={view.step}>
        <PairPrompts screen={screen} onNewCode={view.step === "showing" ? () => void api.pairingOpen("show").then(take, fail) : undefined} />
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

function StepBody({ view, layout }: { view: PairingView; layout: string }) {
  const { copy } = view;
  const [address, setAddress] = useState(false);
  switch (view.step) {
    case "showing":
      return (
        <>
          <p className="pair-body">{view.body}</p>
          <div className="pair-show">
            {view.qr && <Qr text={view.qr} size={layout === "tv" ? 320 : 208} />}
            <div className="pair-show-text">
              {layout === "tv" && <span className="pair-or">{copy.or_type}</span>}
              <code className="pair-code" data-testid="pair-code" aria-label={t("Pairing code")}>
                {view.code}
              </code>
              {view.expires_line && (
                <span className="pair-expires" role="timer">
                  {view.expires_line}
                </span>
              )}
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

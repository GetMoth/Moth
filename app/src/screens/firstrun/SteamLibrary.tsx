import "../../styles/firstrun-steam.css";
import { useCallback, useEffect, useRef, useState, type ClipboardEvent, type ReactNode } from "react";
import { useApi } from "../../api";
import { MothError } from "../../api/errors";
import type { FirstRunCopy } from "../../bindings/FirstRunCopy";
import type { FirstRunSteamPrivate } from "../../bindings/FirstRunSteamPrivate";
import type { SteamKeyState } from "../../bindings/SteamKeyState";
import type { SteamLibraryRead } from "../../bindings/SteamLibraryRead";
import { BrandLogo } from "../../components/BrandLogo";
import { Button } from "../../components/Button";
import { Cover } from "../../components/Cover";
import { Icon } from "../../components/Icon";
import { Input } from "../../components/Input";
import { useToast } from "../../components/toast-context";
import { Dust } from "../../fx";
import { num, t, tp } from "../../i18n/t";
import { useSync } from "../../shell/sync";
import { startSteamAfter } from "./steamRefresh";
import { messageOf } from "../../shell/useUndoable";
import { SteamDialog } from "../settings/SteamDialog";
import { Dots } from "./parts";
import { useScreenActions } from "./screenActions";
import { useFocusOnEnter } from "./useLocalProfile";

type Words = FirstRunCopy["steam_library"];
type Scene = "loading" | "found" | "several" | "no_account" | "nothing" | "installed_only";
type KeyMode = "offer" | "field" | "refused";

const KEY_LENGTH = 32;
const SHELF = 9;

export type SteamLibraryProps = {
  copy: FirstRunCopy;
  /** The Stores screen's private-details words: the button labels and the privacy settings address. */
  privateCopy: FirstRunSteamPrivate | null;
  onBack: () => void;
  onNext: () => void;
  onConnected: (store: string) => void;
};

/** A count's text from `tp`, cut round the number so the number can be drawn large and grouped for the language. */
function Figure({ n, text }: { n: number; text: string }) {
  const raw = String(n);
  const at = text.indexOf(raw);
  const before = at < 0 ? "" : text.slice(0, at).trim();
  const after = at < 0 ? text : text.slice(at + raw.length).trim();
  return (
    <span className="sl-fig">
      {before && <small>{before}</small>}
      <b>{num(n)}</b>
      {after && <small>{after}</small>}
    </span>
  );
}

/** "Signed in today", then days up to 13, weeks up to 59 days, months up to a year, then "last year" (README: Steam library step). */
function signedIn(w: Words, days: number): string {
  if (days <= 0) return w.signed_in_today;
  if (days < 14) return tp(days, "Signed in {} day ago", "Signed in {} days ago");
  if (days < 60) return tp(Math.round(days / 7), "Signed in {} week ago", "Signed in {} weeks ago");
  if (days < 365) return tp(Math.floor(days / 30), "Signed in {} month ago", "Signed in {} months ago");
  return w.signed_in_last_year;
}

function Initial({ name }: { name: string }) {
  return (
    <span className="sl-avatar" aria-hidden="true">
      {[...name.trim()][0]?.toLocaleUpperCase() ?? ""}
    </span>
  );
}

/** The side picture: the library's own covers, most played first, or dim frames while nothing is there. */
function Shelf({ covers, steam }: { covers: string[]; steam: boolean }) {
  const list = covers.slice(0, SHELF);
  const dim = list.length === 0;
  return (
    <div className="sl-shelf" data-dim={dim || undefined} aria-hidden="true">
      {(dim ? Array.from({ length: SHELF }, (_, i) => `empty-${i}`) : list).map((id, i) => (
        <span key={id} className="sl-cv" style={{ animationDelay: `${i * 60}ms` }}>
          {dim ? <span className="sl-cv-empty" /> : <Cover name="" appid={id} thumb={240} radius="var(--radius-control)" />}
        </span>
      ))}
      {steam && (
        <span className="sl-badge">
          <BrandLogo id="steam" size={20} tile={36} />
        </span>
      )}
    </div>
  );
}

type KeyBoxProps = {
  w: Words;
  read: SteamLibraryRead | null;
  /** The installed-only screen's stronger offer. */
  installed: boolean;
  privateCopy: FirstRunSteamPrivate | null;
  /** A Steam refresh this step started is running, and the read after it has not landed. */
  reading: boolean;
  onSaved: () => void;
  onRetry: () => void;
};

/** The optional Steam key under the main action. With an account to pair it with, the key is typed in place; without one, the Steam key dialog asks for the SteamID too. */
function KeyBox({ w, read, installed, privateCopy, reading, onSaved, onRetry }: KeyBoxProps) {
  const api = useApi();
  const toast = useToast();
  const sync = useSync();
  const [mode, setMode] = useState<KeyMode>("offer");
  const [key, setKey] = useState("");
  const [busy, setBusy] = useState(false);
  const [dialog, setDialog] = useState(false);
  const field = useRef<HTMLDivElement>(null);
  const account = read?.chosen ?? null;
  const keyState: SteamKeyState = read?.key.state ?? "none";
  const open = (url: string) => void api.openLink(url).catch((e: unknown) => toast(messageOf(e)));

  const test = (value: string) => {
    const k = value.trim();
    if (!k || !account || busy) return;
    setBusy(true);
    api
      .setSteamCredentials(k, account)
      .then(
        () => {
          setKey("");
          setMode("offer");
          onSaved();
        },
        (e: unknown) => {
          if (e instanceof MothError && e.code === "invalid") {
            setMode("refused");
            return;
          }
          setMode("field");
          toast(messageOf(e));
        },
      )
      .finally(() => setBusy(false));
  };
  const type = (value: string) => {
    setKey(value);
    if (value.trim().length === KEY_LENGTH) test(value);
  };
  const pasted = (e: ClipboardEvent<HTMLInputElement>) => {
    const text = e.clipboardData.getData("text");
    if (!text) return;
    e.preventDefault();
    setKey(text.trim());
    test(text);
  };
  const paste = () => {
    const clip = navigator.clipboard as Clipboard | undefined;
    if (!clip?.readText) {
      field.current?.querySelector("input")?.focus();
      return;
    }
    clip.readText().then(
      (text) => {
        setKey(text.trim());
        test(text);
      },
      () => field.current?.querySelector("input")?.focus(),
    );
  };
  const add = () => (account ? setMode("field") : setDialog(true));

  const nothing = !read || read.state === "no_account" || read.state === "nothing";
  const head = (icon: string, title: string, body: ReactNode) => (
    <span className="sl-key-head">
      <Icon name={icon} />
      <span className="sl-key-text">
        <strong>{title}</strong>
        {body && <span>{body}</span>}
      </span>
    </span>
  );

  let box: ReactNode;
  if (mode !== "offer" && account) {
    box = (
      <div className="sl-key" data-state={mode} ref={field}>
        {head("key", w.key_field_title, w.key_body)}
        <div className="sl-key-field">
          <Input
            label={w.key_label}
            type="password"
            autoComplete="off"
            spellCheck={false}
            value={key}
            disabled={busy}
            onChange={(e) => type(e.target.value)}
            onPaste={pasted}
            hint={
              mode === "refused" ? (
                <span className="sl-key-err" role="alert">
                  {w.key_refused}
                </span>
              ) : undefined
            }
          />
          <span className="sl-key-btns">
            <Button variant="secondary" size="sm" icon="clipboard-text" disabled={busy} onClick={paste}>
              {w.paste}
            </Button>
            <Button variant="ghost" size="sm" icon="arrow-square-out" onClick={() => open(w.key_page_url)}>
              {w.key_page}
            </Button>
            <Button variant="ghost" size="sm" disabled={busy} onClick={() => setMode("offer")}>
              {w.not_now}
            </Button>
          </span>
        </div>
      </div>
    );
  } else if (keyState === "private" && privateCopy) {
    box = (
      <div className="sl-key" data-state="private" role="status">
        {head("eye-slash", w.private_title, w.private_body)}
        <span className="sl-key-btns">
          <Button variant="secondary" size="sm" icon="arrow-square-out" onClick={() => open(privateCopy.settings_url)}>
            {privateCopy.open_settings}
          </Button>
          <Button variant="ghost" size="sm" icon="arrow-clockwise" disabled={sync.scope !== null || reading} onClick={onRetry}>
            {privateCopy.try_again}
          </Button>
        </span>
      </div>
    );
  } else if (reading) {
    box = (
      <div className="sl-key" data-state="reading" role="status" aria-busy="true">
        {head("check-circle", w.added_title, w.key_reading)}
      </div>
    );
  } else if (keyState === "added") {
    const owned = read?.key.owned ?? null;
    const shared = read?.key.shared ?? null;
    const lines = [
      owned === null ? null : tp(owned, "{} of these games is yours.", "{} of these games are yours."),
      shared ? tp(shared, "{} is shared with you by family. Shared games get a small Shared tag.", "{} are shared with you by family. Shared games get a small Shared tag.") : null,
    ].filter((l): l is string => l !== null);
    box = (
      <div className="sl-key" data-state="added" role="status">
        {head("check-circle", w.added_title, lines.join(" "))}
        <span className="sl-key-btns">
          <Button variant="ghost" size="sm" onClick={add}>
            {w.change_key}
          </Button>
        </span>
      </div>
    );
  } else {
    box = (
      <div className="sl-key" data-state="offer">
        {head("key", nothing ? w.key_none_title : w.key_title, nothing ? w.key_none_body : installed ? w.key_body_installed : w.key_body)}
        <span className="sl-key-btns">
          <Button variant="secondary" size="sm" icon="plus" onClick={add}>
            {w.key_add}
          </Button>
        </span>
      </div>
    );
  }
  return (
    <>
      {box}
      {dialog && (
        <SteamDialog
          onClose={() => setDialog(false)}
          onSaved={() => {
            setDialog(false);
            onSaved();
          }}
        />
      )}
    </>
  );
}

const sceneOf = (read: SteamLibraryRead | null, asking: boolean): Scene => {
  if (!read) return "loading";
  if (read.state === "several_accounts" || (asking && read.accounts.length > 1)) return "several";
  return read.state;
};

/**
 * Desktop step 3, "Found your Steam library" (README: First run, Steam library step). Rust reads Steam's own files on this
 * computer before the screen opens; every scene has a way forward that needs nothing typed, and the key stays optional.
 */
export function SteamLibrary({ copy, privateCopy, onBack, onNext, onConnected }: SteamLibraryProps) {
  const api = useApi();
  const toast = useToast();
  const w = copy.steam_library;
  const [read, setRead] = useState<SteamLibraryRead | null>(null);
  const [failed, setFailed] = useState(false);
  const [asking, setAsking] = useState(false);
  const [picked, setPicked] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [folderError, setFolderError] = useState(false);
  const primary = useFocusOnEnter<HTMLButtonElement>();
  const leaving = useRef(false);

  const take = useCallback((r: SteamLibraryRead) => {
    setRead(r);
    if (r.state === "several_accounts") setAsking(true);
  }, []);

  useEffect(() => {
    let live = true;
    api.getSteamLibrary().then(
      (r) => live && take(r),
      () => live && setFailed(true),
    );
    return () => {
      live = false;
    };
  }, [api, take]);

  const scene: Scene = failed ? "nothing" : sceneOf(read, asking);
  const keyState: SteamKeyState = read?.key.state ?? "none";
  const sync = useSync();
  const [reading, setReading] = useState(false);

  const rescan = useCallback(() => {
    api.rescanSteamLibrary().then(take, (e: unknown) => toast(messageOf(e)));
  }, [api, take, toast]);
  const watching = scene === "no_account" || keyState === "private";
  useEffect(() => {
    if (!watching) return;
    window.addEventListener("focus", rescan);
    return () => window.removeEventListener("focus", rescan);
  }, [watching, rescan]);

  const keyed = keyState === "added";
  const forward = useCallback(() => {
    if (keyed) onConnected("steam");
    onNext();
  }, [keyed, onConnected, onNext]);

  const skip = useCallback(() => {
    if (leaving.current) return;
    leaving.current = true;
    api
      .skipSteamLibrary()
      .catch(() => undefined)
      .finally(() => {
        leaving.current = false;
        forward();
      });
  }, [api, forward]);

  const accept = useCallback(async () => {
    if (leaving.current) return;
    leaving.current = true;
    setBusy(true);
    try {
      const chosen = scene === "several" ? (picked ?? read?.accounts[0]?.id ?? null) : null;
      if (scene === "several") {
        if (!chosen) throw new Error(w.several_title);
        await api.pickSteamAccount(chosen);
      }
      await api.acceptSteamLibrary();
      onConnected("steam");
      onNext();
    } catch (e) {
      toast(messageOf(e));
    } finally {
      leaving.current = false;
      setBusy(false);
    }
  }, [api, scene, picked, read, w.several_title, onConnected, onNext, toast]);

  const pick = (id: string) => {
    setPicked(id);
    api.pickSteamAccount(id).then(setRead, (e: unknown) => toast(messageOf(e)));
  };

  const chooseFolder = () => {
    setBusy(true);
    setFolderError(false);
    api
      .chooseSteamFolder()
      .then(
        (r) => {
          setFailed(false);
          take(r);
        },
        () => setFolderError(true),
      )
      .finally(() => setBusy(false));
  };

  const reload = () => api.getSteamLibrary().then(take, (e: unknown) => toast(messageOf(e)));

  /** Refreshes Steam the way Settings does, then reads again: only then are the owned and shared counts, or the private state, real. */
  const refresh = () => {
    setReading(true);
    startSteamAfter(sync, () => void reload().finally(() => setReading(false)));
  };

  const steamScope = sync.scope;
  const wasSteam = useRef(steamScope === "steam");
  useEffect(() => {
    if (steamScope === "steam") wasSteam.current = true;
    else if (steamScope === null && wasSteam.current) {
      wasSteam.current = false;
      void reload();
    }
  });
  const keySaved = () => {
    void reload();
    refresh();
  };

  const takes = scene === "found" || scene === "several";
  useScreenActions({ primary: () => (scene === "loading" ? undefined : takes ? void accept() : skip()), skip });

  const account = read?.accounts.find((a) => a.id === read.chosen) ?? read?.accounts[0] ?? null;
  const hours = read?.minutes === null || read?.minutes === undefined ? null : Math.round(Number(read.minutes) / 60);

  let title: ReactNode;
  let body: string | null = null;
  let figures: ReactNode = null;
  let middle: ReactNode = null;
  let primaryLabel = w.primary;
  let quiet: string | null = w.skip;
  let withKey = true;

  if (scene === "found" && read) {
    title = (
      <>
        {w.found_top && (
          <>
            {w.found_top}
            <br />
          </>
        )}
        <span className="fr-lit-text sl-lit">{w.found_lit}</span>
      </>
    );
    figures = (
      <div className="sl-figs">
        <Figure n={read.games} text={tp(read.games, "{} game", "{} games")} />
        {hours !== null && <Figure n={hours} text={tp(hours, "{} hour", "{} hours")} />}
      </div>
    );
    body = w.found_body;
  } else if (scene === "several" && read) {
    const on = picked ?? read.accounts[0]?.id ?? null;
    title = w.several_title;
    body = w.several_body;
    middle = (
      <div className="sl-accounts" role="radiogroup" aria-label={w.several_label}>
        {read.accounts.map((a) => (
          <label key={a.id} className="sl-acc" data-on={a.id === on || undefined}>
            <input type="radio" name="sl-account" checked={a.id === on} onChange={() => pick(a.id)} />
            <Initial name={a.display_name} />
            <span className="sl-acc-text">
              <b dir="auto">{a.display_name}</b>
              <span>{signedIn(w, a.days_ago)}</span>
            </span>
          </label>
        ))}
      </div>
    );
    primaryLabel = w.several_primary;
    quiet = w.several_none;
    withKey = false;
  } else if (scene === "no_account") {
    title = w.no_account_title;
    body = w.no_account_body;
    middle = (
      <span className="sl-btnrow">
        <Button variant="secondary" icon="arrow-square-out" onClick={() => void api.openSteamClient().catch((e: unknown) => toast(messageOf(e)))}>
          {w.open_steam}
        </Button>
        <Button variant="ghost" icon="arrow-clockwise" onClick={rescan}>
          {w.look_again}
        </Button>
      </span>
    );
    primaryLabel = w.without_steam;
    quiet = null;
  } else if (scene === "nothing") {
    title = w.nothing_title;
    body = w.nothing_body;
    middle = (
      <div className="sl-folder">
        <span className="sl-btnrow">
          <Button variant="secondary" icon="folder-simple" disabled={busy} onClick={chooseFolder}>
            {w.choose_folder}
          </Button>
        </span>
        {folderError && (
          <p className="sl-key-err" role="alert">
            {w.folder_error}
          </p>
        )}
      </div>
    );
    quiet = null;
  } else if (scene === "installed_only" && read) {
    title = (
      <>
        {w.installed_top && (
          <>
            {w.installed_top}
            <br />
          </>
        )}
        <span className="fr-lit-text sl-lit">{w.installed_lit}</span>
      </>
    );
    figures = (
      <div className="sl-figs">
        <Figure n={read.installed} text={tp(read.installed, "{} installed game", "{} installed games")} />
      </div>
    );
    body = w.installed_body;
  } else {
    title = w.found_lit;
    withKey = false;
  }

  const incomplete = (scene === "several" || scene === "found") && (read?.accounts.length ?? 0) > 1 && !keyed;

  return (
    <>
      <Dust n={46} />
      <div className="fr-col fr-ps-col sl-col" data-scene={scene} aria-busy={scene === "loading" || undefined}>
        <Dots copy={copy} step="steam_library" />
        <div className="fr-ps-head sl-head">
          <h1 className="fr-h1 fr-h1-sm sl-h1">{title}</h1>
          {figures}
          {(scene === "found" || scene === "installed_only") && account && (
            <span className="sl-account">
              <Initial name={account.display_name} />
              <span className="sl-account-text">
                <b dir="auto">{account.display_name}</b>
                <span>{w.account_line}</span>
              </span>
            </span>
          )}
          {body && <p className="fr-body">{body}</p>}
          {incomplete && <p className="fr-body">{t("Without a Steam key, only games you have played on this computer are listed, so the list may be incomplete.")}</p>}
        </div>
        {middle}
        <div className="fr-actions fr-actions-start">
          <Button ref={primary} variant="primary" className="fr-primary" disabled={busy || scene === "loading"} onClick={() => (takes ? void accept() : skip())}>
            {primaryLabel}
            <Icon name="arrow-right" />
          </Button>
          {quiet && (
            <Button variant="ghost" className="fr-quiet" disabled={busy} onClick={skip}>
              {quiet}
            </Button>
          )}
        </div>
        {withKey && scene !== "loading" && <KeyBox w={w} read={read} installed={scene === "installed_only"} privateCopy={privateCopy} reading={reading || (sync.scope === "steam" && read?.key.state === "added")} onSaved={keySaved} onRetry={refresh} />}
        <Button variant="ghost" className="fr-quiet fr-back sl-back" icon="arrow-left" onClick={onBack}>
          {w.back}
        </Button>
      </div>
      <div className="fr-side">
        <div className="fr-halo" aria-hidden="true" />
        <Shelf covers={scene === "found" || scene === "several" ? (read?.covers ?? []) : []} steam={scene !== "nothing"} />
      </div>
    </>
  );
}

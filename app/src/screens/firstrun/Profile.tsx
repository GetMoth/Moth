import { useCallback, useEffect, useState, type KeyboardEvent } from "react";
import { useApi } from "../../api";
import type { FirstRunCopy } from "../../bindings/FirstRunCopy";
import type { OptionRow } from "../../bindings/OptionRow";
import type { SettingsChange } from "../../bindings/SettingsChange";
import type { SettingsView } from "../../bindings/SettingsView";
import { Button } from "../../components/Button";
import { Icon } from "../../components/Icon";
import { Input } from "../../components/Input";
import { Dust } from "../../fx";
import { uiLang } from "../../i18n/t";
import { messageOf } from "../../shell/useUndoable";
import { LanguagePicker } from "../settings/LanguagePicker";
import { Dots } from "./parts";
import { useScreenActions } from "./screenActions";
import { useFocusOnEnter } from "./useLocalProfile";

const DRAFT = "moth.firstrun.nickname";

function readDraft(): string | null {
  try {
    return sessionStorage.getItem(DRAFT);
  } catch {
    return null;
  }
}

function writeDraft(value: string | null) {
  try {
    if (value === null) sessionStorage.removeItem(DRAFT);
    else sessionStorage.setItem(DRAFT, value);
  } catch {
    return;
  }
}

/** The device's language as a Moth code, or null: "nb" for a bare "no", the base language otherwise. */
function deviceCode(): string | null {
  if (typeof navigator === "undefined" || !navigator.language) return null;
  const base = navigator.language.toLowerCase().split(/[-_]/)[0] ?? "";
  return base === "no" ? "nb" : base || null;
}

const languageRow = (view: SettingsView): OptionRow | null => view.groups.flatMap((g) => g.rows).find((r) => r.key === "language") ?? null;

export type ProfileProps = { copy: FirstRunCopy; phone?: boolean; onNext: () => void };

/** Step 2: the nickname (Settings' display name), the picture and the language. Continue saves the nickname; Skip saves nothing. */
export function Profile({ copy, phone, onNext }: ProfileProps) {
  const api = useApi();
  const p = copy.profile;
  const [view, setView] = useState<SettingsView | null>(null);
  const [name, setName] = useState<string | null>(readDraft);
  const [picking, setPicking] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const primary = useFocusOnEnter<HTMLButtonElement>();

  useEffect(() => {
    let live = true;
    api.getSettingsView().then(
      (v) => {
        if (!live) return;
        setView(v);
        setName((n) => n ?? v.profile.name.value);
      },
      (e: unknown) => live && setError(messageOf(e)),
    );
    return () => {
      live = false;
    };
  }, [api]);

  const typed = name ?? "";
  const saved = view?.profile.name.value ?? "";
  const picture = view?.profile.avatar_url ?? null;
  const row = view ? languageRow(view) : null;
  const current = row?.options.find((o) => o.on);
  const device = deviceCode();
  const hint = device && device !== uiLang() ? copy.device_languages.find((d) => d.code === device) : undefined;
  const offered = hint && row?.options.some((o) => o.value === hint.code) ? hint : undefined;

  const type = (value: string) => {
    setName(value);
    writeDraft(value);
  };

  const pictureRun = (go: () => Promise<SettingsChange | null>) => {
    setError(null);
    setBusy(true);
    go()
      .then((change) => change && setView(change.view))
      .catch((e: unknown) => setError(messageOf(e)))
      .finally(() => setBusy(false));
  };
  const choose = () => pictureRun(() => api.chooseAvatar({ firstRun: true }));
  const remove = () => pictureRun(() => api.clearAvatar({ firstRun: true }));

  const pickLanguage = (value: string) => {
    setError(null);
    setBusy(true);
    writeDraft(typed);
    api.setSetting("language", value).then(
      () => window.location.reload(),
      (e: unknown) => {
        setBusy(false);
        setError(messageOf(e));
      },
    );
  };

  const next = useCallback(async () => {
    const wanted = typed.trim();
    if (wanted && wanted !== saved) {
      setBusy(true);
      try {
        await api.setDisplayName(wanted, { firstRun: true });
      } catch (e) {
        setBusy(false);
        setError(messageOf(e));
        return;
      }
      setBusy(false);
    }
    writeDraft(null);
    onNext();
  }, [api, typed, saved, onNext]);

  const skip = useCallback(() => {
    writeDraft(null);
    onNext();
  }, [onNext]);

  useScreenActions({ primary: () => void next(), skip });

  const enter = (e: KeyboardEvent<HTMLInputElement>) => {
    if (e.key === "Enter") {
      e.preventDefault();
      void next();
    }
  };

  const initial = (typed.trim()[0] ?? "").toLocaleUpperCase();
  const pictureLabel = picture ? p.change : p.choose;
  const avatarBlock = (
    <div className="fr-ps-avatarblock">
      <button type="button" className="fr-ps-avatar" aria-label={pictureLabel} disabled={busy} onClick={choose}>
        <span className="fr-ps-ring" aria-hidden="true" />
        {picture ? <img src={picture} alt="" /> : initial ? <span className="fr-ps-initial">{initial}</span> : <Icon name="user" className="fr-ps-empty" />}
        <span className="fr-ps-badge" aria-hidden="true">
          <Icon name={picture ? "pencil-simple" : "camera"} />
        </span>
      </button>
      {!phone && (
        <span className="fr-ps-previewname" dir="auto" data-empty={typed.trim() ? undefined : ""}>
          {typed.trim() || p.nickname_empty}
        </span>
      )}
      <div className="fr-ps-picbtns">
        <Button variant="secondary" size="sm" icon="image" disabled={busy} onClick={choose}>
          {pictureLabel}
        </Button>
        {picture && (
          <Button variant="ghost" size="sm" icon="trash" disabled={busy} onClick={remove}>
            {p.remove}
          </Button>
        )}
      </div>
    </div>
  );

  const fields = (
    <div className="fr-ps-fields">
      <Input label={p.nickname} placeholder={p.nickname_placeholder} maxLength={p.nickname_max} autoComplete="nickname" dir="auto" value={typed} onChange={(e) => type(e.target.value)} onKeyDown={enter} />
      <div className="fr-pf-lang">
        <span className="fr-pf-label" id="fr-ps-lang">
          {p.language}
        </span>
        <button type="button" className="fr-lang fr-lang-wide" aria-haspopup="dialog" aria-labelledby="fr-ps-lang fr-ps-lang-now" disabled={!row || busy} onClick={() => setPicking(true)}>
          <Icon name="globe-simple" />
          <span id="fr-ps-lang-now" lang={current && current.value !== "auto" ? current.value : undefined} dir="auto">
            {current ? (current.hint ? `${current.label} · ${current.hint}` : current.label) : ""}
          </span>
          <Icon name="caret-down" className="fr-lang-caret" />
        </button>
        {offered && (
          <div className="fr-lang-suggest" lang={offered.code} dir={offered.rtl ? "rtl" : "ltr"}>
            <Icon name="translate" />
            <span className="fr-lang-suggest-text">{offered.line}</span>
            <Button variant="secondary" size="sm" className="fr-lang-suggest-btn" disabled={busy} onClick={() => pickLanguage(offered.code)}>
              {offered.action}
            </Button>
          </div>
        )}
      </div>
      {error && (
        <p className="fr-ps-error" role="alert">
          {error}
        </p>
      )}
    </div>
  );

  const syncNote = (
    <div className="fr-ps-sync">
      <Icon name="devices" />
      <p>
        <strong>{p.sync_lead}</strong> {p.sync_body}
      </p>
    </div>
  );

  const head = (
    <div className="fr-ps-head">
      <h1 className={phone ? "fr-ps-title" : "fr-h1 fr-h1-sm"}>{p.title}</h1>
      <p className={phone ? "fr-ps-sub" : "fr-body"}>{phone ? p.sub_phone : p.sub}</p>
    </div>
  );

  const picker = picking && row && <LanguagePicker row={row} onClose={() => setPicking(false)} onPick={pickLanguage} />;

  const actions = (
    <>
      <Button ref={primary} variant="primary" className={phone ? "fr-primary fr-ps-go" : "fr-primary"} disabled={busy} onClick={() => void next()}>
        {p.primary}
        <Icon name="arrow-right" />
      </Button>
      <Button variant="ghost" className="fr-quiet" disabled={busy} onClick={skip}>
        {p.skip}
      </Button>
    </>
  );

  if (phone)
    return (
      <>
        <Dust n={46} />
        <div className="fr-ps fr-ps-phone">
          <div className="fr-ps-dots">
            <Dots copy={copy} step="profile" />
          </div>
          <div className="fr-ps-card">
            {head}
            {avatarBlock}
            {fields}
            {syncNote}
            <div className="fr-ps-actions">{actions}</div>
          </div>
        </div>
        {picker}
      </>
    );
  return (
    <>
      <Dust n={46} />
      <div className="fr-col fr-ps-col">
        <Dots copy={copy} step="profile" />
        {head}
        {fields}
        <div className="fr-actions fr-actions-start">{actions}</div>
        {syncNote}
      </div>
      <div className="fr-side">
        <div className="fr-halo" aria-hidden="true" />
        {avatarBlock}
      </div>
      {picker}
    </>
  );
}

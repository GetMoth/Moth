import { useCallback, useEffect, useRef, useState, type KeyboardEvent } from "react";
import { useApi } from "../../api";
import type { FirstRunCopy } from "../../bindings/FirstRunCopy";
import type { FirstRunPaired } from "../../bindings/FirstRunPaired";
import type { OptionRow } from "../../bindings/OptionRow";
import type { SettingsChange } from "../../bindings/SettingsChange";
import type { SettingsView } from "../../bindings/SettingsView";
import { CountLine } from "../settings/CountParts";
import { Button } from "../../components/Button";
import { Icon } from "../../components/Icon";
import { Input } from "../../components/Input";
import { Dust } from "../../fx";
import { uiLang } from "../../i18n/t";
import { useShell } from "../../shell/context";
import { messageOf } from "../../shell/useUndoable";
import { LanguagePicker } from "../settings/LanguagePicker";
import { Dots } from "./parts";
import { clearDraft, deviceCode, readDraft, writeDraft } from "./profileDraft";
import { useScreenActions } from "./screenActions";
import { useFocusOnEnter } from "./useLocalProfile";

const languageRow = (view: SettingsView): OptionRow | null => view.groups.flatMap((g) => g.rows).find((r) => r.key === "language") ?? null;

export type ProfileProps = {
  copy: FirstRunCopy;
  phone?: boolean;
  /** The phone's run: what came over from the paired device, for the title and the "From …" tags. */
  paired?: FirstRunPaired | null;
  /** The last step of the phone's run: the primary reads Finish. */
  last?: boolean;
  onCountShown: () => void;
  onBack?: () => void;
  onNext: () => void;
};

/** Step 2 on desktop, step 4 (the last) on the phone: the display name, the picture and the language (README: First run, Profile). */
export function Profile({ copy, phone, paired, last, onCountShown, onBack, onNext }: ProfileProps) {
  const api = useApi();
  const p = copy.profile;
  const [view, setView] = useState<SettingsView | null>(null);
  const [name, setName] = useState<string | null>(readDraft);
  const [picking, setPicking] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const primary = useFocusOnEnter<HTMLButtonElement>();
  const inFlight = useRef(false);
  const release = useRef<number | undefined>(undefined);
  const shownSaved = useRef<string | null>(null);
  const { revision } = useShell();

  useEffect(() => () => window.clearTimeout(release.current), []);

  useEffect(() => {
    let live = true;
    api.getSettingsView().then(
      (v) => {
        if (!live) return;
        const was = shownSaved.current;
        shownSaved.current = v.profile.name.value;
        setView(v);
        setName((n) => (n === null || n === was ? v.profile.name.value : n));
      },
      (e: unknown) => live && setError(messageOf(e)),
    );
    return () => {
      live = false;
    };
  }, [api, revision]);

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
    if (inFlight.current) return;
    inFlight.current = true;
    setError(null);
    setBusy(true);
    go()
      .then((change) => change && setView(change.view))
      .catch((e: unknown) => setError(messageOf(e)))
      .finally(() => {
        inFlight.current = false;
        setBusy(false);
      });
  };
  const choose = () => pictureRun(() => api.chooseAvatar({ firstRun: true }));
  const remove = () => pictureRun(() => api.clearAvatar({ firstRun: true }));

  const pickLanguage = (value: string) => {
    if (inFlight.current) return;
    inFlight.current = true;
    setError(null);
    setBusy(true);
    writeDraft(typed);
    api.setSetting("language", value).then(
      () => window.location.reload(),
      (e: unknown) => {
        inFlight.current = false;
        setBusy(false);
        setError(messageOf(e));
      },
    );
  };

  const leave = useCallback(() => {
    clearDraft();
    onNext();
    release.current = window.setTimeout(() => {
      inFlight.current = false;
    }, 0);
  }, [onNext]);

  const next = useCallback(async () => {
    if (inFlight.current) return;
    inFlight.current = true;
    const wanted = typed.trim();
    if (wanted && wanted !== saved) {
      setError(null);
      setBusy(true);
      try {
        await api.setDisplayName(wanted, { firstRun: true });
      } catch (e) {
        inFlight.current = false;
        setBusy(false);
        setError(messageOf(e));
        return;
      }
      setBusy(false);
    }
    leave();
  }, [api, typed, saved, leave]);

  const skip = useCallback(() => {
    if (inFlight.current) return;
    inFlight.current = true;
    leave();
  }, [leave]);

  useScreenActions({ primary: () => void next(), skip });

  const enter = (e: KeyboardEvent<HTMLInputElement>) => {
    if (e.key === "Enter" && !e.nativeEvent.isComposing && e.keyCode !== 229) {
      e.preventDefault();
      void next();
    }
  };

  const initial = (typed.trim()[0] ?? "").toLocaleUpperCase();
  const pictureLabel = picture ? p.change : p.choose;
  const nameFrom = typed.trim() && typed.trim() === saved.trim() ? paired?.name_from : null;
  const pictureFrom = picture ? paired?.avatar_from : null;
  const cameOver = !!(paired?.name_from || paired?.avatar_from);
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
          {typed.trim() || p.name_empty}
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
      {pictureFrom && (
        <span className="pf-from">
          <Icon name="devices" />
          {pictureFrom}
        </span>
      )}
    </div>
  );

  const fields = (
    <div className="fr-ps-fields">
      <div className="pf-namefield">
        <Input label={p.name} placeholder={p.name_placeholder} maxLength={p.name_max} autoComplete="nickname" dir={typed ? "auto" : undefined} value={typed} onChange={(e) => type(e.target.value)} onKeyDown={enter} />
        {nameFrom && (
          <span className="pf-from" data-testid="name-from">
            <Icon name="devices" />
            {nameFrom}
          </span>
        )}
      </div>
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
      <h1 className={phone ? "fr-ps-title" : "fr-h1 fr-h1-sm"}>{phone && cameOver && paired ? paired.profile_title : p.title}</h1>
      <p className={phone ? "fr-ps-sub" : "fr-body"}>{phone ? (cameOver && paired ? paired.profile_sub : p.sub_phone) : p.sub}</p>
    </div>
  );

  const picker = picking && row && <LanguagePicker row={row} onClose={() => setPicking(false)} onPick={pickLanguage} />;

  const actions = (
    <>
      <Button ref={primary} variant="primary" className={phone ? "fr-primary fr-ps-go" : "fr-primary"} disabled={busy} onClick={() => void next()}>
        {last ? copy.phone.finish : p.primary}
        <Icon name={last ? "check" : "arrow-right"} />
      </Button>
      <Button variant="ghost" className="fr-quiet" disabled={busy} onClick={skip}>
        {p.skip}
      </Button>
      {onBack && (
        <Button variant="ghost" className="fr-quiet fr-back pf-back" icon="arrow-left" disabled={busy} onClick={onBack}>
          {copy.phone.back}
        </Button>
      )}
    </>
  );

  if (phone)
    return (
      <>
        <Dust n={46} />
        <div className="fr-ps fr-ps-phone pf-profile">
          <div className="fr-ps-dots">
            <Dots copy={copy} step="profile" phone />
          </div>
          <div className="fr-ps-card">
            {head}
            {avatarBlock}
            {fields}
            {last && <CountLine onShown={onCountShown} />}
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

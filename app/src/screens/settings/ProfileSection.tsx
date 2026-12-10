import { handleOk } from "./handle";
import { useId, useState, type FormEvent } from "react";
import { useApi } from "../../api";
import type { ProfileSection as ProfileView } from "../../bindings/ProfileSection";
import type { SettingsChange } from "../../bindings/SettingsChange";
import { Button } from "../../components/Button";
import { ProfilePicture } from "../../components/ProfilePicture";
import { Input } from "../../components/Input";
import { messageOf } from "../../shell/useUndoable";
import { useOpenDetail } from "./detailContext";
import { Section } from "./Section";
import { t } from "../../i18n/t";

function NameForm({ section, onSave }: { section: ProfileView; onSave: (name: string) => void }) {
  const [name, setName] = useState(section.name.value);
  const dirty = name.trim() !== section.name.value;
  const submit = (e: FormEvent) => {
    e.preventDefault();
    if (dirty) onSave(name);
  };
  return (
    <form className="st-name" onSubmit={submit}>
      <Input label={section.name.label} hint={section.name.hint} placeholder={section.name.placeholder} maxLength={40} value={name} onChange={(e) => setName(e.target.value)} />
      <Button type="submit" size="sm" disabled={!dirty}>
        {section.name.save_label}
      </Button>
    </form>
  );
}

function HandleForm({ section, onSave }: { section: ProfileView; onSave: (handle: string) => void }) {
  const field = section.handle_field;
  const [value, setValue] = useState(field.value);
  const dirty = value.trim().toLowerCase() !== field.value;
  const valid = handleOk(value, field.min, field.max);
  const wrong = dirty && value.trim() !== "" && !valid;
  const errorId = useId();
  const submit = (e: FormEvent) => {
    e.preventDefault();
    if (dirty && valid) onSave(value);
  };
  return (
    <form className="st-name" onSubmit={submit} data-testid="handle-form">
      <Input label={field.label} hint={field.hint} placeholder={field.placeholder} maxLength={field.max + 1} autoComplete="off" spellCheck={false} aria-invalid={wrong || undefined} aria-describedby={wrong ? errorId : undefined} value={value} onChange={(e) => setValue(e.target.value)} />
      <Button type="submit" size="sm" disabled={!dirty || !valid}>
        {field.save_label}
      </Button>
      {wrong && (
        <p id={errorId} className="st-note st-keyfield-error" role="alert">
          {t("Handles use {} to {} letters, numbers, dots and underscores. No spaces.", field.min, field.max)}
        </p>
      )}
    </form>
  );
}

function PictureRow({ section, onChange }: { section: ProfileView; onChange: (run: () => Promise<SettingsChange>) => Promise<unknown> }) {
  const api = useApi();
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const hasPicture = section.avatar_url !== null;
  const run = (go: () => Promise<SettingsChange | null>) => {
    setError(null);
    setBusy(true);
    void go()
      .then((change) => (change ? onChange(() => Promise.resolve(change)) : undefined))
      .catch((e: unknown) => setError(messageOf(e)))
      .finally(() => setBusy(false));
  };
  return (
    <div className="st-picture" role="group" aria-labelledby="st-picture-label">
      <span className="st-picture-preview" data-testid="picture-preview">
        <ProfilePicture url={section.avatar_url}>{section.initial}</ProfilePicture>
      </span>
      <span className="st-picture-text">
        <span className="st-row-label" id="st-picture-label">
          {t("Profile picture")}
        </span>
        <span className="st-note">{t("Stays on this device. Replaces your initial.")}</span>
        {error && (
          <span className="st-picture-error" role="alert">
            {error}
          </span>
        )}
      </span>
      <Button variant="secondary" size="sm" icon="image" disabled={busy} onClick={() => run(() => api.chooseAvatar())}>
        {t("Choose picture…")}
      </Button>
      {hasPicture && (
        <Button variant="ghost" size="sm" icon="trash" disabled={busy} onClick={() => run(() => api.clearAvatar())}>
          {t("Remove")}
        </Button>
      )}
    </div>
  );
}

export function Profile({ section, onChange }: { section: ProfileView; onChange: (run: () => Promise<SettingsChange>) => Promise<unknown> }) {
  const api = useApi();
  return (
    <Section head={section.head}>
      <PictureRow section={section} onChange={onChange} />
      <NameForm key={section.name.value} section={section} onSave={(name) => void onChange(() => api.setDisplayName(name))} />
      <HandleForm key={section.handle_field.value} section={section} onSave={(handle) => void onChange(() => api.setHandle(handle))} />
    </Section>
  );
}

/** The Profile page's first card: picture, name and handle, with Edit opening the full profile. */
export function ProfileSummary({ section }: { section: ProfileView }) {
  const open = useOpenDetail();
  return (
    <section id="st-profile" className="st-section st-me" aria-label={section.head.title}>
      <div className="st-section-body">
        <div className="st-me-row">
          {section.avatar_url ? <img className="st-picture-preview" src={section.avatar_url} alt="" /> : <span className="st-picture-preview">{section.initial}</span>}
          <span className="st-row-text">
            <span className="st-me-name">{section.name.value || section.name.placeholder}</span>
            {section.handle && <span className="st-row-sub">{section.handle}</span>}
          </span>
          <Button size="sm" variant="secondary" onClick={() => open({ id: "profile", title: section.head.title })}>
            {t("Edit")}
          </Button>
        </div>
      </div>
    </section>
  );
}

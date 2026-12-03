import { useRef, type FormEvent, type ReactNode } from "react";
import type { ApiKeyDialogCopy } from "../../bindings/ApiKeyDialogCopy";
import { Button } from "../../components/Button";
import { Dialog } from "../../components/Dialog";
import { Icon } from "../../components/Icon";
import { useTvKeyboard } from "../../pad/useTvKeyboard";

/** Every word comes from Rust. Steam's own copy carries an extra SteamID label, which its dialog renders itself. */
export type KeyDialogCopy = ApiKeyDialogCopy;

type Props = {
  copy: KeyDialogCopy;
  /** Fields after the key (Steam's SteamID). */
  children?: ReactNode;
  /** The steps to get a key, numbered above the key field. */
  guide?: string[];
  /** One plain line under the steps. */
  guardNote?: string;
  error: string | null;
  busy: boolean;
  /** Called with the typed key; the field is emptied at once so the key does not linger in the page. */
  onSubmit: (key: string) => void;
  onClose: () => void;
  idPrefix: string;
};

/** The shared body of the Steam and API-key dialogs: intro, where to get the key, the key field, saved line, buttons. */
export function KeyDialogView({ copy, children, guide, guardNote, error, busy, onSubmit, onClose, idPrefix }: Props) {
  const keyRef = useRef<HTMLInputElement>(null);
  const kb = useTvKeyboard(keyRef, copy.key_label, { secret: true });
  const submit = (e: FormEvent) => {
    e.preventDefault();
    const key = keyRef.current?.value.trim() ?? "";
    if (keyRef.current) keyRef.current.value = "";
    onSubmit(key);
  };
  return (
    <Dialog title={copy.title} closeLabel="Close" onClose={onClose} className="st-steam">
      <form className="st-steam-form" onSubmit={submit}>
        <p>{copy.intro}</p>
        <div className="st-copy">
          <span>{copy.key_page_label}</span>
          <input readOnly value={copy.key_page} aria-label={copy.key_page_aria} onClick={(e) => e.currentTarget.select()} />
        </div>
        {guide && guide.length > 0 && (
          <ol className="st-steam-guide" data-testid="steam-key-guide">
            {guide.map((step) => (
              <li key={step}>{step}</li>
            ))}
          </ol>
        )}
        {guardNote && <p className="st-note">{guardNote}</p>}
        <div className="field m-field">
          <label htmlFor={`${idPrefix}-key`}>{copy.key_label}</label>
          <input id={`${idPrefix}-key`} ref={keyRef} className="input" type="password" autoComplete="off" spellCheck={false} {...kb.props} />
          {kb.dialog}
        </div>
        {children}
        {error && (
          <span role="alert" className="au-error">
            <Icon name="warning-circle" />
            {error}
          </span>
        )}
        {copy.saved && (
          <p className="st-steam-saved" role="status">
            <Icon name="check-circle" />
            <span>{copy.saved}</span>
          </p>
        )}
        <div className="dialog-actions">
          <Button variant="ghost" onClick={onClose}>
            {copy.close_label}
          </Button>
          <Button variant="primary" type="submit" disabled={busy}>
            {copy.submit_label}
          </Button>
        </div>
      </form>
    </Dialog>
  );
}

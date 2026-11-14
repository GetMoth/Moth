import type { ReleaseNotes } from "../bindings/ReleaseNotes";
import { Button } from "../components/Button";
import { Dialog } from "../components/Dialog";
import { t } from "../i18n/t";

type Props = {
  notes: ReleaseNotes;
  heading: string;
  onClose: () => void;
  /** Present before an install: the button that goes ahead. Absent after an update: just Close. */
  confirm?: string;
  onConfirm?: () => void;
};

/** The release notes for one version: shown before Update, and once after an update. */
export function WhatsNewDialog({ notes, heading, onClose, confirm, onConfirm }: Props) {
  return (
    <Dialog
      title={t("{} in {}", heading, notes.version)}
      kicker={notes.date}
      onClose={onClose}
      actions={
        <>
          <Button variant="ghost" onClick={onClose}>
            {confirm ? t("Not now") : t("Close")}
          </Button>
          {confirm && onConfirm && <Button onClick={onConfirm}>{confirm}</Button>}
        </>
      }
    >
      <p data-row="notes-summary">{notes.summary}</p>
      <ul data-row="notes-changes">
        {notes.changes.map((c) => (
          <li key={c}>{c}</li>
        ))}
      </ul>
    </Dialog>
  );
}

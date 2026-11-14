import { Dialog } from "../components/Dialog";
import { SHORTCUTS } from "../shell/keymap";
import { t } from "../i18n/t";

/** `?` anywhere outside a text field (Phase 12g). */
export function ShortcutsDialog({ onClose }: { onClose: () => void }) {
  return (
    <Dialog title={t("Keyboard shortcuts")} onClose={onClose} closeLabel={t("Close")} className="dg-keys">
      <dl className="dg-keys-list">
        {SHORTCUTS.map((s) => (
          <div key={s.keys}>
            <dt>
              <kbd>{s.keys}</kbd>
            </dt>
            <dd>{s.label}</dd>
          </div>
        ))}
      </dl>
    </Dialog>
  );
}

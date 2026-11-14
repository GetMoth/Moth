import { useEffect, useState } from "react";
import { useApi } from "../api";
import type { Diagnosis } from "../bindings/Diagnosis";
import type { UmuHelp } from "../bindings/UmuHelp";
import { Button } from "../components/Button";
import { Dialog } from "../components/Dialog";
import { DialogError } from "../components/DialogError";
import { Icon } from "../components/Icon";
import { useToast } from "../components/toast-context";
import { messageOf } from "../shell/useUndoable";
import { t } from "../i18n/t";

/** How to get umu-launcher: this distribution's command with Copy, or its releases page; then
 *  "Check again". Shared by the card Play opens and the support check (Phase 14c). */
function UmuSteps({ help, onFound }: { help: UmuHelp; onFound: () => void }) {
  const api = useApi();
  const toast = useToast();
  const [failed, setFailed] = useState<string | null>(null);
  const copy = () => {
    if (!help.command) return;
    navigator.clipboard.writeText(help.command).then(
      () => toast(t("Copied.")),
      () => toast(t("Moth couldn't copy it. Select the command and copy it yourself.")),
    );
  };
  const check = () => {
    setFailed(null);
    api.getProtonStatus().then((s) => {
      if (s?.ok) {
        toast(t("umu-launcher found. Play starts Windows games through Proton now."));
        onFound();
      } else toast(t("umu-launcher still isn't found. Once it's installed, check again."));
    }, (e: unknown) => setFailed(messageOf(e)));
  };
  return (
    <div className="dg-umu">
      <p>{help.body}</p>
      {help.command ? (
        <div className="dg-umu-command">
          <code>{help.command}</code>
          <Button size="sm" variant="secondary" icon="copy" onClick={copy}>
            {help.copy_label}
          </Button>
        </div>
      ) : (
        <Button variant="secondary" icon="arrow-square-out" onClick={() => void api.openUmuPage().catch((e: unknown) => setFailed(messageOf(e)))}>
          {help.link_label}
        </Button>
      )}
      <p className="dg-how-sub">{help.timer_note}</p>
      <DialogError message={failed} />
      <Button variant="ghost" icon="arrows-clockwise" onClick={check}>
        {help.check_label}
      </Button>
    </div>
  );
}

export function UmuDialog({ help, onClose }: { help: UmuHelp; onClose: () => void }) {
  return (
    <Dialog title={help.title} onClose={onClose} closeLabel={t("Close")} className="dg-umu-dialog">
      <UmuSteps help={help} onFound={onClose} />
    </Dialog>
  );
}

/** "Check Windows games support" from Settings → Tracking: each line in plain words, with what to
 *  do said once for a line that isn't fine. */
export function WindowsSupportDialog({ onClose }: { onClose: () => void }) {
  const api = useApi();
  const toast = useToast();
  const [d, setD] = useState<Diagnosis | null>(null);
  const load = () => void api.getWindowsSupport().then(setD, (e: unknown) => toast(messageOf(e)));
  useEffect(load, [api, toast]);
  return (
    <Dialog title={d?.title ?? t("Windows games support")} onClose={onClose} closeLabel={t("Close")} className="dg-umu-dialog">
      {!d && <p className="dg-how-sub">{t("Checking…")}</p>}
      {d && (
        <ul className="dg-diag" aria-label={t("What Moth checked")}>
          {d.lines.map((l) => (
            <li key={l.label} className="dg-diag-line" data-ok={l.ok}>
              <Icon name={l.ok ? "check-circle" : "warning-circle"} size={18} />
              <span className="dg-diag-text">
                <span className="dg-diag-label">{l.label}</span>
                <span className="dg-diag-value">{l.value}</span>
                {l.fix && <span className="dg-how-sub">{l.fix}</span>}
              </span>
            </li>
          ))}
        </ul>
      )}
      {d?.help && <UmuSteps help={d.help} onFound={load} />}
    </Dialog>
  );
}

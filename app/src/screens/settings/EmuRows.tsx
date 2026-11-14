import { useCallback, useEffect, useState } from "react";
import { useApi } from "../../api";
import type { EmulationChange } from "../../bindings/EmulationChange";
import type { EmulationView } from "../../bindings/EmulationView";
import { Button } from "../../components/Button";
import { ChoiceSelect } from "../../components/Input";
import { useToast } from "../../components/toast-context";
import { useShell } from "../../shell/context";
import { messageOf } from "../../shell/useUndoable";
import { t } from "../../i18n/t";

/** Settings → Tracking: emulated games' folders per system and which emulator starts each system
 *  (Phase 14e). Every word comes from Rust. */
export function EmuRows() {
  const api = useApi();
  const toast = useToast();
  const { bumpRevision } = useShell();
  const [view, setView] = useState<EmulationView | null>(null);
  const [system, setSystem] = useState("snes");
  const [busy, setBusy] = useState(false);

  const load = useCallback(() => {
    api.getEmulation().then(setView, (e: unknown) => toast(messageOf(e)));
  }, [api, toast]);
  useEffect(load, [load]);

  const apply = (run: () => Promise<EmulationChange>) => {
    setBusy(true);
    run()
      .then(
        (change) => {
          setView(change.view);
          if (change.toast) toast(change.toast);
          bumpRevision();
        },
        (e: unknown) => toast(messageOf(e)),
      )
      .finally(() => setBusy(false));
  };

  if (!view) return null;
  return (
    <div className="st-row st-emu" data-testid="emu-rows">
      <span className="st-row-text">
        <span className="st-row-label">{view.title}</span>
        <span className="st-row-sub">{view.sub}</span>
        {view.folders.length === 0 && (
          <span className="st-row-sub">{view.empty}</span>
        )}
        {view.folders.length > 0 && (
          <ul className="st-folders" aria-label={view.title}>
            {view.folders.map((f) => (
              <li key={f.path} className="st-folder">
                <span className="st-folder-name" title={f.path}>
                  {f.sub}
                  <span className="st-row-sub"> {f.path}</span>
                </span>
                <Button
                  size="xs"
                  variant="ghost"
                  aria-label={`${f.remove_label} ${f.path}`}
                  disabled={busy}
                  onClick={() => apply(() => api.removeEmuFolder(f.path))}
                >
                  {f.remove_label}
                </Button>
              </li>
            ))}
          </ul>
        )}
        {view.used.map((s) => (
          <span key={s.id} className="st-emu-system">
            <span className="st-row-sub">
              {s.name}: {s.line}
            </span>
            {s.emulators.length > 1 && (
              <ChoiceSelect
                className="input"
                aria-label={t("Emulator for {}", s.name)}
                value={s.chosen ?? ""}
                disabled={busy}
                options={s.emulators.map((e) => ({ value: e.id, label: e.label }))}
                onChange={(e) =>
                  apply(() => api.setEmuDefault(s.id, e.target.value))
                }
              />
            )}
          </span>
        ))}
        <span className="st-row-sub">{view.rules}</span>
      </span>
      <span className="st-emu-add">
        <ChoiceSelect
          className="input"
          aria-label={view.system_label}
          value={system}
          options={view.systems.map((s) => ({ value: s.id, label: s.label }))}
          onChange={(e) => setSystem(e.target.value)}
        />
        <Button
          size="sm"
          variant="secondary"
          icon="folder-plus"
          disabled={busy}
          onClick={() => apply(() => api.addEmuFolder(system))}
        >
          {view.add_label}
        </Button>
        {view.folders.length > 0 && (
          <Button
            size="sm"
            variant="ghost"
            icon="arrows-clockwise"
            disabled={busy}
            onClick={() => apply(() => api.scanEmulated())}
          >
            {view.scan_label}
          </Button>
        )}
      </span>
    </div>
  );
}

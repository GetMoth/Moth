import { useEffect, useState } from "react";
import { useApi } from "../api";
import type { LaunchSetupChange } from "../bindings/LaunchSetupChange";
import type { LaunchSetupView } from "../bindings/LaunchSetupView";
import type { ProgramChoice } from "../bindings/ProgramChoice";
import { Button } from "../components/Button";
import { Dialog } from "../components/Dialog";
import { ChoiceSelect, Input, PlainTextarea } from "../components/Input";
import { useToast } from "../components/toast-context";
import { useShell } from "../shell/context";
import { t } from "../i18n/t";
import { usePlayGame } from "../shell/usePlayGame";
import { messageOf, useUndoable, useUndoToast } from "../shell/useUndoable";

export type HowItStartsDialogProps = {
  appid: string;
  name: string;
  onClose: () => void;
};

/** Which program Moth starts for a game no launcher can start, and with which arguments (Phase 14b). */
export function HowItStartsDialog({
  appid,
  name,
  onClose,
}: HowItStartsDialogProps) {
  const api = useApi();
  const toast = useToast();
  const play = usePlayGame();
  const undoable = useUndoable();
  const showUndo = useUndoToast();
  const { bumpRevision } = useShell();
  const [view, setView] = useState<LaunchSetupView | null>(null);
  const [extra, setExtra] = useState<ProgramChoice[]>([]);
  const [program, setProgram] = useState<string | null>(null);
  const [args, setArgs] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [env, setEnv] = useState("");
  const [proton, setProton] = useState<string | null>(null);
  const [emulator, setEmulator] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [warned, setWarned] = useState<{ env: string; text: string } | null>(null);

  useEffect(() => {
    api.getLaunchSetup(appid).then(
      (v) => {
        setView(v);
        setProgram(v.program);
        setArgs(v.args);
        setEnv(v.advanced?.env ?? "");
        setProton(v.advanced?.proton ?? null);
        setEmulator(v.emu?.chosen ?? null);
      },
      (e: unknown) => setError(messageOf(e)),
    );
  }, [api, appid]);

  const choices = [...extra, ...(view?.programs ?? [])];
  const pickOther = async () => {
    const picked = await api
      .pickLaunchProgram(appid)
      .catch((e: unknown) => (setError(messageOf(e)), null));
    if (!picked) return;
    setExtra((x) => [picked, ...x.filter((c) => c.path !== picked.path)]);
    setProgram(picked.path);
    setError(null);
  };
  const saveEmulator = async (thenStart: boolean) => {
    setBusy(true);
    let said: string;
    try {
      said = await api.setEmuGameEmulator(appid, emulator);
    } catch (e) {
      setError(messageOf(e));
      setBusy(false);
      return;
    }
    bumpRevision();
    onClose();
    if (!thenStart) return toast(said);
    try {
      await play(appid, name);
    } catch (e) {
      toast(messageOf(e));
    }
  };
  const save = async (thenStart: boolean) => {
    if (view?.emu) return saveEmulator(thenStart);
    if (!program) return;
    setBusy(true);
    const done: LaunchSetupChange[] = [];
    let said = t("Saved.");
    try {
      const adv = view?.advanced;
      const saveProgram = async () => {
        const change = await api.setLaunchProgram(appid, program, args);
        said = change.toast;
        return change;
      };
      const confirmed = warned?.env === env;
      const saveAdvanced = () => api.setLaunchAdvanced(appid, env, proton, confirmed);
      const changed = adv && (env !== adv.env || proton !== adv.proton);
      if (changed && !confirmed) {
        const text = await api.checkLaunchEnv(env);
        if (text) {
          setWarned({ env, text });
          setBusy(false);
          return;
        }
      }
      const steps = !changed ? [saveProgram] : view?.program ? [saveAdvanced, saveProgram] : [saveProgram, saveAdvanced];
      for (const step of steps) done.push(await step());
    } catch (e) {
      let stuck = false;
      for (const c of done.reverse())
        await api.undo(c.undo).catch(() => {
          stuck = true;
        });
      if (done.length) bumpRevision();
      setError(stuck ? `${messageOf(e)} ${t("Some changes couldn't be undone.")}` : messageOf(e));
      setBusy(false);
      return;
    }
    bumpRevision();
    onClose();
    if (!thenStart) return showUndo(said, done.map((c) => c.undo));
    try {
      await play(appid, name);
    } catch (e) {
      toast(messageOf(e));
    }
  };
  const reset = async () => {
    setError(null);
    if (await undoable(() => api.resetLaunchProgram(appid), undefined, setError)) onClose();
  };

  return (
    <Dialog
      title={t("How it starts")}
      kicker={name}
      onClose={onClose}
      closeLabel={t("Close")}
      className="dg-how"
      actions={
        <>
          {!view?.emu && (
            <Button variant="ghost" onClick={() => void reset()}>
              {t("Use what Moth found")}
            </Button>
          )}
          <Button
            variant="secondary"
            disabled={(!program && !view?.emu) || busy}
            onClick={() => void save(false)}
          >
            {t("Save")}
          </Button>
          <Button
            variant="primary"
            icon="play"
            disabled={(!program && !view?.emu) || busy}
            onClick={() => void save(true)}
          >
            {t("Save and start")}
          </Button>
        </>
      }
    >
      {view?.emu ? (
        <>
          <p className="dg-how-sub">{view.line}</p>
          <div
            role="radiogroup"
            aria-label={t("Emulator")}
            className="dg-how-programs"
          >
            <label className="dg-how-program">
              <input
                type="radio"
                name="dg-how-emu"
                checked={emulator === null}
                onChange={() => setEmulator(null)}
              />
              <span className="dg-how-label">{view.emu.default_label}</span>
            </label>
            {view.emu.choices.map((c) => (
              <label key={c.id} className="dg-how-program">
                <input
                  type="radio"
                  name="dg-how-emu"
                  checked={emulator === c.id}
                  onChange={() => setEmulator(c.id)}
                />
                <span className="dg-how-label">{c.label}</span>
              </label>
            ))}
          </div>
        </>
      ) : (
        <>
          <p className="dg-how-sub">
            {t("No launcher starts {}. Choose the program that starts it.", name)}
          </p>
          <div
            role="radiogroup"
            aria-label={t("Program")}
            className="dg-how-programs"
          >
            {choices.map((c) => (
              <label key={c.path} className="dg-how-program">
                <input
                  type="radio"
                  name="dg-how-program"
                  checked={program === c.path}
                  onChange={() => setProgram(c.path)}
                />
                <span className="dg-how-label">{c.label}</span>
                {c.recommended && <span className="dg-how-tag">{t("Suggested")}</span>}
              </label>
            ))}
            {view && choices.length === 0 && (
              <p className="dg-how-sub">
                {t("Moth found no program in the game's folder.")}
              </p>
            )}
          </div>
          <Button
            variant="ghost"
            icon="folder-open"
            onClick={() => void pickOther()}
          >
            {t("Choose another…")}
          </Button>
          <Input
            label={t("Arguments")}
            placeholder={t("Optional, for example -windowed")}
            value={args}
            onChange={(e) => setArgs(e.target.value)}
          />
        </>
      )}
      {view?.advanced && (
        <details className="dg-how-advanced">
          <summary>{view.advanced.title}</summary>
          <label className="dg-how-field">
            <span>{view.advanced.proton_label}</span>
            <ChoiceSelect
              value={proton ?? ""}
              title={view.advanced.proton_label}
              options={[{ value: "", label: view.advanced.default_proton }, ...view.advanced.protons.map((p) => ({ value: p.path, label: p.name }))]}
              onChange={(e) => setProton(e.target.value || null)}
            />
          </label>
          <label className="dg-how-field">
            <span>{view.advanced.env_label}</span>
            <PlainTextarea
              rows={3}
              keyboardTitle={view.advanced.env_label}
              spellCheck={false}
              value={env}
              placeholder="DXVK_HUD=fps"
              onChange={(e) => setEnv(e.target.value)}
            />
            <span className="dg-how-sub">{view.advanced.env_hint}</span>
          </label>
        </details>
      )}
      {view?.note && <p className="dg-how-note">{view.note}</p>}
      {warned?.env === env && (
        <p className="dg-how-error" role="alert">
          {warned.text} {t("Press Save again to keep it.")}
        </p>
      )}
      {error && (
        <p className="dg-how-error" role="alert">
          {error}
        </p>
      )}
    </Dialog>
  );
}

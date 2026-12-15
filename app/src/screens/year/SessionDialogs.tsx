import { useEffect, useState } from "react";
import { useApi } from "../../api";
import type { GameChoice } from "../../bindings/GameChoice";
import type { SessionItem } from "../../bindings/SessionItem";
import type { YearSessionEdit } from "../../bindings/YearSessionEdit";
import { Button } from "../../components/Button";
import { Dialog } from "../../components/Dialog";
import { Input, Select } from "../../components/Input";
import { useToast } from "../../components/toast-context";
import { DateTimeStepper } from "../../pad/DateTimeStepper";
import { dateOf, withDate } from "../../pad/dates";
import { TimeField } from "../../components/TimeField";
import { NumberStepper } from "../../pad/NumberStepper";
import { minutesLabel } from "../../pad/dates";
import { LAYER_RANK } from "../../pad/promptRegistry";
import { promptsFor } from "../../pad/prompts";
import { usePadAction } from "../../pad/usePadAction";
import { usePrompts } from "../../pad/usePrompts";
import { GamePicker } from "../../dialogs/GamePicker";
import { useDisplay } from "../../shell/display";
import { useSingleFlight } from "../../shell/useSingleFlight";
import { messageOf } from "../../shell/useUndoable";
import { t } from "../../i18n/t";

export type Change = (edit: YearSessionEdit) => Promise<boolean>;
export type Pending = { kind: "edit" | "split" | "move"; item: SessionItem };
export type SessionDialogProps = { pending: Pending; change: Change; onClose: () => void };

function Shell({ title, ready, onSave, onClose, children }: { title: string; ready: boolean; onSave: () => void; onClose: () => void; children: React.ReactNode }) {
  usePrompts("save-dialog", promptsFor("log"), LAYER_RANK);
  usePadAction(
    "pad-menu",
    () => {
      if (ready) onSave();
      return true;
    },
    { overLayers: true },
  );
  return (
    <Dialog
      title={title}
      onClose={onClose}
      className="dg-log"
      actions={
        <>
          <Button variant="ghost" onClick={onClose}>
            {t("Cancel")}
          </Button>
          <Button variant="primary" disabled={!ready} onClick={onSave}>
            {t("Save")}
          </Button>
        </>
      }
    >
      <div className="dg-stack">{children}</div>
    </Dialog>
  );
}

const sameMinute = (a: string, b: string) => a.slice(0, 16) === b.slice(0, 16);

function EditSession({ item, change, onClose }: { item: SessionItem; change: Change; onClose: () => void }) {
  const [start, setStart] = useState(item.start);
  const [end, setEnd] = useState(item.end);
  const { busy, once } = useSingleFlight();
  const changed = !sameMinute(start, item.start) || !sameMinute(end, item.end);
  const save = () =>
    once(async () => {
      if (await change({ action: "edit", id: item.id, start, end })) onClose();
    });
  const { tv } = useDisplay();
  return (
    <Shell title={t("Edit {}", item.name)} ready={!busy && !!start && !!end && changed} onSave={() => void save()} onClose={onClose}>
      {tv ? (
        <>
          <DateTimeStepper label={t("Started")} value={start} onChange={setStart} />
          <DateTimeStepper label={t("Ended")} value={end} onChange={setEnd} />
        </>
      ) : (
        <>
          <DateAndTime label={t("Started")} value={start} onChange={setStart} />
          <DateAndTime label={t("Ended")} value={end} onChange={setEnd} />
        </>
      )}
    </Shell>
  );
}

function DateAndTime({ label, value, onChange }: { label: string; value: string; onChange: (next: string) => void }) {
  return (
    <div className="dg-field-row dg-date-time">
      <Input label={label} type="date" value={dateOf(value)} onChange={(e) => e.target.value && onChange(withDate(value, e.target.value))} />
      <TimeField aria-label={t("{}: time", label)} value={value.slice(11, 16)} onChange={(time) => onChange(`${dateOf(value)}T${time}`)} />
    </div>
  );
}

function SplitSession({ item, change, onClose }: { item: SessionItem; change: Change; onClose: () => void }) {
  const [at, setAt] = useState(String(Math.max(1, Math.round(item.minutes / 2))));
  const minutes = Number(at);
  const { busy, once } = useSingleFlight();
  const save = () =>
    once(async () => {
      if (await change({ action: "split", id: item.id, at_minutes: minutes })) onClose();
    });
  const { tv } = useDisplay();
  return (
    <Shell title={t("Split {}", item.name)} ready={!busy && Number.isFinite(minutes) && minutes > 0} onSave={() => void save()} onClose={onClose}>
      {tv ? (
        <NumberStepper label={t("split point")} value={minutes} min={1} max={Math.max(1, item.minutes - 1)} step={5} format={minutesLabel} note={t("Split after · {} · {}", item.time_label, item.length_label)} onChange={(n) => setAt(String(n))} />
      ) : (
        <Input label={t("Split after (minutes)")} type="number" min={1} step={1} value={at} onChange={(e) => setAt(e.target.value)} hint={`${item.time_label} · ${item.length_label}`} />
      )}
    </Shell>
  );
}

function useGames(): GameChoice[] {
  const api = useApi();
  const toast = useToast();
  const [games, setGames] = useState<GameChoice[]>([]);
  useEffect(() => {
    void api.getLogSessionView().then((v) => setGames(v.games), (e: unknown) => toast(messageOf(e)));
  }, [api, toast]);
  return games;
}

function MoveSession({ item, change, onClose }: { item: SessionItem; change: Change; onClose: () => void }) {
  const games = useGames();
  const [appid, setAppid] = useState(item.appid);
  const { busy, once } = useSingleFlight();
  const { tv } = useDisplay();
  const choices: GameChoice[] = games.some((g) => g.appid === item.appid) ? games : [{ appid: item.appid, name: item.name, default_device: item.device, devices: [item.device] }, ...games];
  const options = choices.map((g) => ({ value: g.appid, label: g.name }));
  const save = () =>
    once(async () => {
      if (await change({ action: "move", id: item.id, appid })) onClose();
    });
  return (
    <Shell title={t("Move to another game")} ready={!busy && games.length > 0 && appid !== item.appid} onSave={() => void save()} onClose={onClose}>
      {tv ? <Select label={t("Game")} value={appid} onChange={(e) => setAppid(e.target.value)} options={options} /> : <GamePicker games={choices} value={appid} onPick={setAppid} />}
    </Shell>
  );
}

export function SessionDialog({ pending, change, onClose }: SessionDialogProps) {
  const props = { item: pending.item, change, onClose };
  if (pending.kind === "edit") return <EditSession {...props} />;
  if (pending.kind === "split") return <SplitSession {...props} />;
  return <MoveSession {...props} />;
}

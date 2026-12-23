import { useId, useRef, useState } from "react";
import { useApi } from "../../api";
import type { HeldBlock } from "../../bindings/HeldBlock";
import type { HeldBlockItem } from "../../bindings/HeldBlockItem";
import type { ImportReport as Report } from "../../bindings/ImportReport";
import type { ReportGroup } from "../../bindings/ReportGroup";
import type { ReportItem } from "../../bindings/ReportItem";
import type { SameBlock } from "../../bindings/SameBlock";
import type { SameGuess } from "../../bindings/SameGuess";
import { Button } from "../../components/Button";
import { coverImage, useCoverUrlsVersion } from "../../components/coverImage";
import { useToast } from "../../components/toast-context";
import { messageOf } from "../../shell/useUndoable";
import { t } from "../../i18n/t";

type Answer = { kind: "merged"; undo: string } | { kind: "kept" };
type HeldAnswer = { kind: "applied"; prefix: string; label: string; undo: string | null } | { kind: "skipped"; undo: string | null };

function HeldMatches({ block, onChanged }: { block: HeldBlock; onChanged: () => void }) {
  const api = useApi();
  const toast = useToast();
  const [answers, setAnswers] = useState<Record<string, HeldAnswer>>({});
  const [remember, setRemember] = useState<Record<string, boolean>>({});
  const [busyKeys, setBusyKeys] = useState<ReadonlySet<string>>(() => new Set());
  const busyRef = useRef(new Set<string>());

  const setBusy = (key: string, on: boolean) => {
    if (on) busyRef.current.add(key);
    else busyRef.current.delete(key);
    setBusyKeys(new Set(busyRef.current));
  };

  const pick = async (item: HeldBlockItem, choice: string, label: string) => {
    if (busyRef.current.has(item.key)) return;
    setBusy(item.key, true);
    try {
      const done = await api.resolveCsvImportMatch(block.token, item.key, choice, remember[item.key] ? item.remember_scope : null);
      setAnswers((prev) => ({
        ...prev,
        [item.key]:
          choice === "skip"
            ? { kind: "skipped", undo: done.undo }
            : { kind: "applied", prefix: done.applied ? block.added : done.toast, label, undo: done.undo },
      }));
      toast(done.toast);
      onChanged();
    } catch (e) {
      toast(messageOf(e));
    } finally {
      setBusy(item.key, false);
    }
  };

  const undo = async (item: HeldBlockItem, token: string) => {
    if (busyRef.current.has(item.key)) return;
    setBusy(item.key, true);
    try {
      await api.undo(token);
      setAnswers((prev) => {
        const next = { ...prev };
        delete next[item.key];
        return next;
      });
      onChanged();
    } catch (e) {
      toast(messageOf(e));
    } finally {
      setBusy(item.key, false);
    }
  };

  return (
    <section className="st-same st-held" aria-label={block.title}>
      <div className="st-same-head">
        <h3>{block.title}</h3>
        <span className="st-same-count">{block.count}</span>
      </div>
      {block.items.map((item) => {
        const answer = answers[item.key];
        const busy = busyKeys.has(item.key);
        return (
          <div key={item.key} className="st-held-row">
            <div className="st-held-head">
              <b>{item.title}</b>
              {(item.detail || item.line) && (
                <span className="st-held-meta">{[item.detail, item.line].filter(Boolean).join(" · ")}</span>
              )}
            </div>
            {answer?.kind === "applied" ? (
              <span className="st-same-done">
                {answer.prefix} · {answer.label}
                {answer.undo && (
                  <button type="button" disabled={busy} onClick={() => void undo(item, answer.undo!)}>
                    {block.undo}
                  </button>
                )}
              </span>
            ) : answer?.kind === "skipped" ? (
              <span className="st-same-done">
                {block.skipped}
                {answer.undo && (
                  <button type="button" disabled={busy} onClick={() => void undo(item, answer.undo!)}>
                    {block.undo}
                  </button>
                )}
              </span>
            ) : (
              <>
                <div className="st-held-choices">
                  {item.candidates.map((c) => (
                    <Button key={c.appid} variant="secondary" size="sm" disabled={busy} onClick={() => void pick(item, c.appid, `${c.name} (${c.store})`)}>
                      {c.name} ({c.store})
                    </Button>
                  ))}
                  <Button variant="ghost" size="sm" disabled={busy} onClick={() => void pick(item, "skip", block.skip)}>
                    {block.skip}
                  </Button>
                </div>
                <label className="st-held-remember">
                  <input type="checkbox" checked={!!remember[item.key]} onChange={(e) => setRemember((prev) => ({ ...prev, [item.key]: e.target.checked }))} />
                  <span>{item.remember_label}</span>
                </label>
              </>
            )}
          </div>
        );
      })}
    </section>
  );
}

function Side({ name, appid, sub }: { name: string; appid: string; sub: string }) {
  return (
    <span className="st-same-side">
      <span className="st-same-cv" style={{ backgroundImage: coverImage(name, appid) }} />
      <span className="st-same-names">
        <b>{name}</b>
        <span>{sub}</span>
      </span>
    </span>
  );
}

function SameGames({ block, onChanged }: { block: SameBlock; onChanged: () => void }) {
  const api = useApi();
  const toast = useToast();
  const [answers, setAnswers] = useState<Record<string, Answer>>({});
  const set = (pair: SameGuess, answer: Answer | null) =>
    setAnswers((prev) => {
      const next = { ...prev };
      if (answer) next[pair.new_appid] = answer;
      else delete next[pair.new_appid];
      return next;
    });
  const merge = async (pair: SameGuess) => {
    try {
      const done = await api.addCopy(pair.new_appid, pair.existing_appid);
      set(pair, { kind: "merged", undo: done.undo });
      onChanged();
    } catch (e) {
      toast(messageOf(e));
    }
  };
  const undo = async (pair: SameGuess, token: string) => {
    try {
      await api.undo(token);
      set(pair, null);
      onChanged();
    } catch (e) {
      toast(messageOf(e));
    }
  };
  const open = block.pairs.filter((p) => !answers[p.new_appid]);
  const mergeAll = async () => {
    for (const pair of open) await merge(pair);
  };
  const keepAll = () => open.forEach((p) => set(p, { kind: "kept" }));

  return (
    <section className="st-same" aria-label={block.title}>
      <div className="st-same-head">
        <h3>{block.title}</h3>
        <span className="st-same-count">{block.count}</span>
        {open.length > 0 && (
          <span className="st-same-acts">
            <Button variant="secondary" size="sm" onClick={() => void mergeAll()}>{block.merge_all}</Button>
            <Button variant="ghost" size="sm" onClick={keepAll}>{block.keep_all}</Button>
          </span>
        )}
      </div>
      <p className="st-same-note">{block.note}</p>
      {block.pairs.map((pair) => {
        const answer = answers[pair.new_appid];
        return (
          <div key={pair.new_appid} className="st-same-pair">
            <Side name={pair.new_name} appid={pair.new_appid} sub={block.new_sub} />
            <Side name={pair.existing_name} appid={pair.existing_appid} sub={block.existing_sub} />
            {answer?.kind === "merged" ? (
              <span className="st-same-done">
                {block.merged}
                <button type="button" onClick={() => void undo(pair, answer.undo)}>{block.undo}</button>
              </span>
            ) : answer?.kind === "kept" ? (
              <span className="st-same-done">{block.kept}</span>
            ) : (
              <span className="st-same-acts">
                <Button variant="primary" size="sm" onClick={() => void merge(pair)}>{block.merge}</Button>
                <Button variant="secondary" size="sm" onClick={() => set(pair, { kind: "kept" })}>{block.keep}</Button>
              </span>
            )}
          </div>
        );
      })}
    </section>
  );
}

const SHOWN = 5;

function Item({ item, undoLabel, undoneLabel, done, onUndo }: { item: ReportItem; undoLabel: string; undoneLabel: string; done: boolean; onUndo: (token: string) => void }) {
  const nameId = useId();
  const token = item.undo;
  return (
    <li className="st-ritem" data-undone={done || undefined}>
      {item.appid !== null && <span className="st-same-cv" style={{ backgroundImage: coverImage(item.name, item.appid) }} />}
      <span className="st-ritem-text">
        <b id={nameId}>{item.name}</b>
        {item.line !== null && <span>{item.line}</span>}
      </span>
      {item.detail && <span className="st-ritem-detail">{item.detail}</span>}
      {done ? (
        <span className="st-ritem-done" role="status">{undoneLabel}</span>
      ) : (
        token !== null && (
          <Button variant="ghost" size="sm" icon="arrow-counter-clockwise" aria-describedby={nameId} onClick={() => onUndo(token)}>
            {undoLabel}
          </Button>
        )
      )}
    </li>
  );
}

function Group({ group, undoLabel, undoneLabel, onChanged }: { group: ReportGroup; undoLabel: string; undoneLabel: string; onChanged: () => void }) {
  const api = useApi();
  const toast = useToast();
  const headId = useId();
  const [all, setAll] = useState(false);
  const [undone, setUndone] = useState<ReadonlySet<string>>(new Set());
  const undo = async (token: string) => {
    try {
      await api.undo(token);
      setUndone((prev) => new Set(prev).add(token));
      onChanged();
    } catch (e) {
      toast(messageOf(e));
    }
  };
  const rest = group.items.length - SHOWN;
  const shown = all || rest <= 1 ? group.items : group.items.slice(0, SHOWN);
  return (
    <section className="st-rgroup" data-group={group.id} data-undoable={group.items.some((i) => i.undo !== null) || undefined} aria-labelledby={headId}>
      <div className="st-same-head">
        <h3 id={headId}>{group.title}</h3>
        <span className="st-same-count">{group.items.length}</span>
      </div>
      <ul className="st-ritems">
        {shown.map((item, i) => (
          <Item key={i} item={item} undoLabel={undoLabel} undoneLabel={undoneLabel} done={item.undo !== null && undone.has(item.undo)} onUndo={(t) => void undo(t)} />
        ))}
      </ul>
      {shown.length < group.items.length && (
        <button type="button" className="st-rmore" onClick={() => setAll(true)}>
          {t("+{} more", rest)}
        </button>
      )}
    </section>
  );
}

export function ImportReport({ report, onChanged, onUndo, onDone }: { report: Report; onChanged: () => void; onUndo?: () => void; onDone?: () => void }) {
  useCoverUrlsVersion();
  if (report.nothing_new) {
    return (
      <div className="st-report st-report-state" role="status" aria-label={t("Import summary")}>
        <h3>{report.nothing_new.title}</h3>
        <p>{report.nothing_new.body}</p>
        {onDone && (
          <span className="st-report-acts">
            <Button variant="secondary" size="sm" onClick={onDone}>{report.nothing_new.done}</Button>
          </span>
        )}
      </div>
    );
  }
  return (
    <div className="st-report" role="status" aria-label={t("Import summary")}>
      <span className="st-row-label">{report.headline}</span>
      <dl className="st-report-tiles">
        {report.counts.map((c) => (
          <div key={c.label}>
            <dd>{c.value}</dd>
            <dt>{c.label}</dt>
          </div>
        ))}
      </dl>
      <p className="st-report-note">{report.note}</p>
      {onUndo && (
        <span className="st-report-acts">
          <Button variant="secondary" size="sm" icon="arrow-counter-clockwise" onClick={onUndo}>{report.undo_label}</Button>
        </span>
      )}
      {report.held && report.held.token && <HeldMatches key={report.held.token} block={report.held} onChanged={onChanged} />}
      {report.same && <SameGames block={report.same} onChanged={onChanged} />}
      {report.conflicts.length > 0 && (
        <ul className="st-report-list">
          {report.conflicts.map((c, i) => (
            <li key={i}>{c}</li>
          ))}
        </ul>
      )}
      {report.groups.map((g) => (
        <Group key={g.id} group={g} undoLabel={report.undo_item} undoneLabel={report.undone} onChanged={onChanged} />
      ))}
    </div>
  );
}

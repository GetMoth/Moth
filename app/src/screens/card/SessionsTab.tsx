import { useState } from "react";
import { useApi } from "../../api";
import type { YearSessionEdit } from "../../bindings/YearSessionEdit";
import { useToast } from "../../components/toast-context";
import { Deferred } from "../../shell/Deferred";
import { lazyNamed, openWhenLoaded } from "../../shell/lazyLoad";
import { messageOf, useUndoable } from "../../shell/useUndoable";
import type { Pending } from "../year/SessionDialogs";
import { SessionLabels } from "./SessionLabels";
import type { SessionEntry } from "../../bindings/SessionEntry";
import type { SessionKind } from "../../bindings/SessionKind";
import type { SessionsTab as Sessions } from "../../bindings/SessionsTab";
import { BrandLogo } from "../../components/BrandLogo";
import { Button } from "../../components/Button";
import { Icon } from "../../components/Icon";
import { useDisplay } from "../../shell/display";
import { TvBrand } from "../../tv/logos";
import { FixHoursBox } from "./FixHoursBox";
import type { CardMutations } from "./useCardMutations";
import { t } from "../../i18n/t";

const SessionDialog = lazyNamed(() => import("../year/SessionDialogs"), "SessionDialog");

type Fixes = { keep: (id: number) => void; edit: (day: string, id: number) => void };

const KIND_ICON: Record<SessionKind, { name: string; fill?: boolean }> = {
  recorded: { name: "circle", fill: true },
  logged: { name: "hand" },
  timer: { name: "timer" },
};

/** Twelve months, the busiest in lavender (history), quiet ones as a hairline. */
function Months({ months, busiest }: { months: Sessions["months"]; busiest: number | null }) {
  return (
    <div className="cd-months" role="img" aria-label={[t("Sessions by month"), months.filter((m) => m.height > 0).map((m) => m.tip).join(", ")].filter(Boolean).join(". ")}>
      {months.map((m, i) => (
        <div key={i} className="cd-month" title={m.tip} data-tier={m.tier} data-busiest={i === busiest}>
          <span style={{ height: `${m.height}%` }} />
          <span>{m.letter}</span>
        </div>
      ))}
    </div>
  );
}

function Entry({ s, day, fixes }: { s: SessionEntry; day: string; fixes: Fixes }) {
  const kind = KIND_ICON[s.kind];
  const { tv } = useDisplay();
  return (
    <li className="cd-session">
      {tv ? <TvBrand id={s.logo} kind="row" /> : <BrandLogo id={s.logo} tile={28} size={15} tint={16} />}
      <span className="cd-session-what">
        {s.device} <em>{s.time}</em>
      </span>
      <SessionLabels s={{ ...s, typed: s.kind === "logged" }} onKeep={() => fixes.keep(s.id)} onEdit={() => fixes.edit(day, s.id)} />
      {s.kind === "logged" ? (
        <span className="cd-kind" aria-hidden="true" />
      ) : s.kind === "recorded" ? (
        <span className="cd-kind" title={s.kind_label}>
          <Icon name={kind.name} fill={kind.fill} />
          <span className="m-sr-only">{s.kind_label}</span>
        </span>
      ) : (
        <span className="cd-badge" data-kind={s.kind}>
          <Icon name={kind.name} fill={kind.fill} />
          {s.kind_label}
        </span>
      )}
      <span className="cd-session-len">{s.length_label}</span>
    </li>
  );
}

function Days({ days, fixes }: { days: Sessions["days"]; fixes: Fixes }) {
  return (
    <div className="cd-days">
      {days.map((d) => (
        <section key={d.day} className="cd-day" aria-label={d.day_label}>
          <h3 className="cd-day-head">
            <span>{d.day_label}</span>
            {d.sessions.length > 1 && <span>{d.total_label}</span>}
          </h3>
          <ul className="cd-day-list">
            {d.sessions.map((s, i) => (
              <Entry key={i} s={s} day={d.day} fixes={fixes} />
            ))}
          </ul>
        </section>
      ))}
    </div>
  );
}

/** Answers a session label from the card: keep a wrong-clock session's times, or open the session's edit dialog. */
function useFixes() {
  const api = useApi();
  const toast = useToast();
  const undoable = useUndoable();
  const [pending, setPending] = useState<Pending | null>(null);
  const change = async (edit: YearSessionEdit) => (await undoable(() => api.editYearSession(edit))) !== null;
  const fixes: Fixes = {
    keep: (id) => void change({ action: "keep_times", id }),
    edit: (day, id) =>
      void api.getDaySessions(day).then(
        (d) => {
          const item = d.items.find((i) => i.id === id);
          if (item) openWhenLoaded([SessionDialog], () => setPending({ kind: "edit", item }));
        },
        (e: unknown) => toast(messageOf(e)),
      ),
  };
  const dialog = pending && (
    <Deferred>
      <SessionDialog pending={pending} change={change} onClose={() => setPending(null)} />
    </Deferred>
  );
  return { fixes, dialog };
}

export function SessionsTab({ appid, sessions, mutations }: { appid: string; sessions: Sessions; mutations: CardMutations }) {
  const [fixing, setFixing] = useState(false);
  const { fixes, dialog } = useFixes();
  return (
    <div className="cd-pane-tight">
      <div className="cd-count-row">
        <span className="cd-count">{sessions.count_label}</span>
        <span className="cd-last">{sessions.last_line}</span>
      </div>
      <Months months={sessions.months} busiest={sessions.busiest_month} />
      <Days days={sessions.days} fixes={fixes} />
      {sessions.more_label && <span className="cd-note">{sessions.more_label}</span>}
      {sessions.idle_line && sessions.count > 0 && <span className="cd-note">{sessions.idle_line}</span>}
      <div className="cd-pair">
        <Button variant="secondary" icon="plus" onClick={mutations.logTime}>
          {t("Log missed play")}
        </Button>
        <Button variant="secondary" icon="wrench" aria-expanded={fixing} onClick={() => setFixing((f) => !f)}>
          {t("Total looks wrong?")}
        </Button>
      </div>
      {fixing && <FixHoursBox appid={appid} fix={sessions.fix} onFix={mutations.fixHours} />}
      {dialog}
    </div>
  );
}

import { useEffect, useRef, useState } from "react";
import { useApi } from "../../api";
import type { SessionsPage } from "../../bindings/SessionsPage";
import type { YearSessionEdit } from "../../bindings/YearSessionEdit";
import { useToast } from "../../components/toast-context";
import { Deferred } from "../../shell/Deferred";
import { lazyNamed, openWhenLoaded } from "../../shell/lazyLoad";
import { messageOf, useUndoable } from "../../shell/useUndoable";
import type { Pending } from "../year/SessionDialogs";
import { PopMenu } from "./PopMenu";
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

const PAGE_STEP = 30;

type Fixes = {
  keep: (id: number) => void;
  act: (kind: Pending["kind"], day: string, id: number) => void;
  remove: (id: number) => void;
};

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

function Entry({ s, day, dayLabel, fixes }: { s: SessionEntry; day: string; dayLabel: string; fixes: Fixes }) {
  const kind = KIND_ICON[s.kind];
  const { tv } = useDisplay();
  const items = [
    { id: "edit", label: t("Edit times"), icon: "pencil-simple", run: () => fixes.act("edit", day, s.id) },
    { id: "split", label: t("Split"), icon: "scissors", run: () => fixes.act("split", day, s.id) },
    { id: "move", label: t("Move to another game"), icon: "arrows-left-right", run: () => fixes.act("move", day, s.id) },
    { id: "delete", label: t("Delete"), icon: "trash", danger: true, run: () => fixes.remove(s.id) },
  ];
  return (
    <li className="cd-session">
      {tv ? <TvBrand id={s.logo} kind="row" /> : <BrandLogo id={s.logo} tile={28} size={15} tint={16} />}
      <span className="cd-session-what">
        {s.device} <em>{s.time}</em>
      </span>
      <SessionLabels s={{ ...s, typed: s.kind === "logged" }} onKeep={() => fixes.keep(s.id)} onEdit={() => fixes.act("edit", day, s.id)} />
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
      <PopMenu
        label={t("Session options")}
        align="end"
        items={items}
        trigger={(props) => <Button variant="ghost" size="sm" iconOnly icon="dots-three" className="cd-session-more" aria-label={t("Options for {}", `${dayLabel}, ${s.device} ${s.time}`)} {...props} />}
      />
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
            {d.sessions.map((s) => (
              <Entry key={s.id} s={s} day={d.day} dayLabel={d.day_label} fixes={fixes} />
            ))}
          </ul>
        </section>
      ))}
    </div>
  );
}

/** Answers a session action from the card: keep a wrong-clock session's times, edit/split/move via SessionDialog, or delete with Undo. */
function useFixes(appid: string) {
  const api = useApi();
  const toast = useToast();
  const undoable = useUndoable();
  const [pending, setPending] = useState<{ appid: string; value: Pending } | null>(null);
  const seqRef = useRef(0);
  useEffect(() => {
    seqRef.current += 1;
    return () => {
      seqRef.current += 1;
    };
  }, [appid]);
  const change = async (edit: YearSessionEdit) => (await undoable(() => api.editYearSession(edit))) !== null;
  const fixes: Fixes = {
    keep: (id) => void change({ action: "keep_times", id }),
    act: (kind, day, id) => {
      const seq = ++seqRef.current;
      void api.getDaySessions(day).then(
        (d) => {
          if (seqRef.current !== seq) return;
          const item = d.items.find((i) => i.id === id);
          if (item) openWhenLoaded([SessionDialog], () => { if (seqRef.current === seq) setPending({ appid, value: { kind, item } }); });
        },
        (e: unknown) => {
          if (seqRef.current === seq) toast(messageOf(e));
        },
      );
    },
    remove: (id) => void change({ action: "delete", id }),
  };
  const activePending = pending && pending.appid === appid ? pending.value : null;
  const dialog = activePending && (
    <Deferred>
      <SessionDialog pending={activePending} change={change} onClose={() => setPending(null)} />
    </Deferred>
  );
  return { fixes, dialog };
}

export function SessionsTab({ appid, sessions, mutations }: { appid: string; sessions: Sessions; mutations: CardMutations }) {
  const api = useApi();
  const toast = useToast();
  const [fixing, setFixing] = useState(false);
  const [expanded, setExpanded] = useState<{ appid: string; limit: number; attempt: number } | null>(null);
  const [page, setPage] = useState<{ appid: string; limit: number; attempt: number; sessions: Sessions; data: SessionsPage } | null>(null);
  const [failed, setFailed] = useState<{ appid: string; limit: number; attempt: number; sessions: Sessions } | null>(null);
  const pageSeq = useRef(0);
  const { fixes, dialog } = useFixes(appid);

  const expandedLimit = expanded?.appid === appid ? expanded.limit : null;
  const expandedAttempt = expanded?.appid === appid ? expanded.attempt : 0;
  useEffect(() => {
    const seq = ++pageSeq.current;
    if (expandedLimit === null) {
      return () => {
        pageSeq.current += 1;
      };
    }
    api.getCardSessions(appid, expandedLimit).then(
      (next) => {
        if (pageSeq.current !== seq) return;
        setPage({ appid, limit: expandedLimit, attempt: expandedAttempt, sessions, data: next });
        setFailed(null);
      },
      (e: unknown) => {
        if (pageSeq.current !== seq) return;
        toast(messageOf(e));
        setPage((p) => (p?.sessions === sessions ? p : null));
        setFailed({ appid, limit: expandedLimit, attempt: expandedAttempt, sessions });
      },
    );
    return () => {
      pageSeq.current += 1;
    };
  }, [api, appid, sessions, expandedLimit, expandedAttempt, toast]);

  const activePage = page && page.appid === appid ? page.data : null;
  const settled = (page !== null && page.appid === appid && page.limit === expandedLimit && page.attempt === expandedAttempt && page.sessions === sessions)
    || (failed !== null && failed.appid === appid && failed.limit === expandedLimit && failed.attempt === expandedAttempt && failed.sessions === sessions);
  const loadingMore = expandedLimit !== null && !settled;
  const days = activePage ? activePage.days : sessions.days;
  const moreLabel = activePage ? activePage.more_label : sessions.more_label;
  const shown = activePage ? activePage.shown : days.reduce((n, d) => n + d.sessions.length, 0);

  const loadMore = () => {
    if (loadingMore) return;
    const nextLimit = shown + PAGE_STEP;
    setFailed(null);
    setExpanded((prev) => ({ appid, limit: nextLimit, attempt: (prev?.attempt ?? 0) + 1 }));
  };

  return (
    <div className="cd-pane-tight">
      <div className="cd-count-row">
        <span className="cd-count">{sessions.count_label}</span>
        <span className="cd-last">{sessions.last_line}</span>
      </div>
      <Months months={sessions.months} busiest={sessions.busiest_month} />
      <Days days={days} fixes={fixes} />
      {moreLabel && (
        <Button variant="ghost" size="sm" icon="caret-down" className="cd-more-sessions" disabled={loadingMore} aria-busy={loadingMore} onClick={loadMore}>
          {moreLabel}
        </Button>
      )}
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

import { useState } from "react";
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

function Entry({ s }: { s: SessionEntry }) {
  const kind = KIND_ICON[s.kind];
  const { tv } = useDisplay();
  return (
    <li className="cd-session">
      {tv ? <TvBrand id={s.logo} kind="row" /> : <BrandLogo id={s.logo} tile={28} size={15} tint={16} />}
      <span className="cd-session-what">
        {s.device} <em>{s.time}</em>
      </span>
      {s.kind === "recorded" ? (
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

function Days({ days }: { days: Sessions["days"] }) {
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
              <Entry key={i} s={s} />
            ))}
          </ul>
        </section>
      ))}
    </div>
  );
}

export function SessionsTab({ appid, sessions, mutations }: { appid: string; sessions: Sessions; mutations: CardMutations }) {
  const [fixing, setFixing] = useState(false);
  return (
    <div className="cd-pane-tight">
      <div className="cd-count-row">
        <span className="cd-count">{sessions.count_label}</span>
        <span className="cd-last">{sessions.last_line}</span>
      </div>
      <Months months={sessions.months} busiest={sessions.busiest_month} />
      <Days days={sessions.days} />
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
    </div>
  );
}

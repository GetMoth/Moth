import type { CSSProperties } from "react";
import { MothHost, RwCover } from "../parts";
import { glyphs } from "../partsUtil";
import { Reveal } from "../reveal";
import { staggerAt } from "../revealUtil";
import type { BodyProps } from "../types";
import { num, t } from "../../../i18n/t";

type Segment = { key: string; label: string; hours: string; flex: number; current: boolean; before: boolean; alpha: number };

function segments(body: BodyProps<"all_time">["body"]): Segment[] {
  const out: Segment[] = [];
  if (body.before_label !== null && body.before_hours > 0) {
    out.push({ key: "before", label: t("Before Moth"), hours: body.before_label, flex: body.before_hours, current: false, before: true, alpha: 0.28 });
  }
  let past = 0;
  for (const y of body.years) {
    out.push({ key: y.label, label: y.label, hours: y.hours_label, flex: Math.max(y.hours, 0.001), current: y.current, before: false, alpha: y.current ? 1 : Math.min(0.7, 0.45 + past * 0.25) });
    if (!y.current) past += 1;
  }
  return out;
}

export function AllTime({ chapter, body }: BodyProps<"all_time">) {
  const bar = segments(body);
  const current = body.years.find((y) => y.current)?.label;
  const finishedBy = body.finished_by_year.map((f) => f.label === current ? t("{} this year", f.count) : t("{} in the year {}", f.count, f.label)).join(", ");
  const joined = body.library_at_join !== null && body.added_since !== null ? t("{} when you started, {} added since", num(body.library_at_join), num(body.added_since)) : null;
  const most = body.most_played;
  return (
    <div className="rwa rwc-at">
      <Reveal as="span" className="rwa-kick rwc-gold-text">
        {body.joined_label ? `${chapter.kicker} · ${body.joined_label}` : chapter.kicker}
      </Reveal>
      <div className="rwa-fit rwc-fit" style={{ "--ch": glyphs(body.total_label) } as CSSProperties}>
        <div className="rwc-lit">
          <MothHost heap n={18} size={1.7} pad={60} after={0.4} />
          <Reveal kind="pop" delay={0.15} className="rwc-pop">
            <span aria-hidden="true" className="rwc-halo" style={{ "--halo": "var(--rw-amber, 255,179,71)" } as CSSProperties} />
            <h2 className="rwc-hero rwa-wing">{body.total_label}</h2>
          </Reveal>
        </div>
      </div>
      <Reveal as="p" delay={0.4} className="rwc-title rwc-at-line">
        {body.line}
      </Reveal>
      {bar.length > 0 && (
        <div className="rwc-at-barwrap">
          <div className="rwc-at-bar" role="img" aria-label={bar.map((s) => `${s.label} ${s.hours}`).join(", ")}>
            {bar.map((s, i) => (
              <Reveal
                key={s.key}
                kind="growX"
                delay={staggerAt(0.5, i, 0.25)}
                className="rwc-at-seg"
                data-before={s.before}
                data-current={s.current}
                style={{ flex: s.flex, "--a": s.alpha } as CSSProperties}
              />
            ))}
          </div>
          <Reveal kind="fade" delay={1.2} className="rwc-at-captions">
            {body.before_label !== null && (
              <span className="rwc-at-before">
                <b>{t("{} before Moth", body.before_label)}</b>
              </span>
            )}
            {body.with_moth_label !== null && (
              <span className="rwc-at-with">
                <b>{t("{} with Moth", body.with_moth_label)}</b>
              </span>
            )}
            <span className="rwc-at-years">
              {body.years.map((y) => (
                <span key={y.label} data-current={y.current}>
                  <b>{y.hours_label}</b> {y.current ? t("{}, this year", y.label) : y.label}
                </span>
              ))}
            </span>
          </Reveal>
          {body.provenance_note && (
            <Reveal kind="fade" delay={1.25} as="p" className="rwc-note rwc-at-prov">
              {body.provenance_note}
            </Reveal>
          )}
        </div>
      )}
      <div className="rwc-at-tiles">
        {body.library !== null && (
          <Reveal delay={1.3} className="rwc-tile">
            <span className="rwc-tile-k">{t("Library")}</span>
            <span className="rwc-tile-n">
              {num(body.library)}
              <small>{t("games")}</small>
            </span>
            {joined && <span className="rwc-tile-s">{joined}</span>}
          </Reveal>
        )}
        {body.finished_total > 0 && (
          <Reveal delay={1.42} className="rwc-tile">
            <span className="rwc-tile-k">{t("Finished since Moth started")}</span>
            <span className="rwc-tile-n">
              {body.finished_total}
              <small>{t("games")}</small>
            </span>
            {finishedBy && <span className="rwc-tile-s">{finishedBy}</span>}
          </Reveal>
        )}
        {most && (
          <Reveal delay={1.54} className="rwc-tile rwc-tile-cover">
            <RwCover cover={most.cover} className="rwc-tile-art" />
            <div className="rwc-tile-body">
              <span className="rwc-tile-k">{t("Most played, ever")}</span>
              <span className="rwc-tile-name">{most.cover.name}</span>
              <span className="rwc-tile-big">{most.total_label}</span>
              {most.before_label && <span className="rwc-tile-s">{t("{} of it before Moth", most.before_label)}</span>}
            </div>
          </Reveal>
        )}
      </div>
    </div>
  );
}

import type { CSSProperties } from "react";
import type { DeviceBar } from "../../../bindings/DeviceBar";
import type { StoreBucket } from "../../../bindings/StoreBucket";
import { brandColor as colourOf, brandInk } from "../../../brand/brands";
import { BrandLogo } from "../../../components/BrandLogo";
import { MothHost, RwCover } from "../parts";
import { Reveal } from "../reveal";
import { staggerAt } from "../revealUtil";
import { hoursText, labelAt, pieSlices, pullOut } from "../pie";
import type { BodyProps } from "../types";
import { t, tp } from "../../../i18n/t";

const LABEL_MIN = 0.07;
const PULL = 3.2;

function Pie({ rows }: { rows: DeviceBar[] }) {
  const slices = pieSlices(rows.map((r) => r.hours));
  const lit = rows.findIndex((r) => r.top);
  const litAt = lit >= 0 && slices.some((s) => s.index === lit) ? lit : (slices[0]?.index ?? -1);
  return (
    <div className="rwb-pie">
      <span aria-hidden="true" className="rwb-pie-halo" />
      <MothHost chart n={18} size={1.6} pad={60} after={0.9} />
      <svg viewBox="0 0 100 100" className="rwb-pie-svg" role="img" aria-label={rows.map((r) => `${r.name} ${r.share_label}`).join(", ")}>
        {slices.map((s, i) => {
          const row = rows[s.index]!;
          const isLit = s.index === litAt && slices.length > 1;
          const at = isLit ? pullOut(s.mid, PULL) : { x: 0, y: 0 };
          return (
            <Reveal key={`${row.name}-${s.index}`} as="g" kind="fade" delay={staggerAt(0.2, i, 0.15)}>
              <path d={s.d} data-lit={isLit} data-logo={row.logo} style={{ fill: colourOf(row.logo), transform: `translate(${at.x.toFixed(2)}px, ${at.y.toFixed(2)}px)` }} />
            </Reveal>
          );
        })}
      </svg>
      {slices.map((s, i) => {
        const row = rows[s.index]!;
        if (s.share < LABEL_MIN) return null;
        const p = labelAt(s.mid, s.full);
        const pull = s.index === litAt && slices.length > 1 ? pullOut(s.mid, PULL) : { x: 0, y: 0 };
        return (
          <Reveal key={`l-${row.name}-${s.index}`} kind="fade" delay={staggerAt(0.7, i, 0.15)} className="rwb-pie-label" style={{ left: `${p.x + pull.x}%`, top: `${p.y + pull.y}%`, color: brandInk(row.logo) } as CSSProperties}>
            <BrandLogo id={row.logo} size="max(18px, calc(var(--pie) * 0.075))" color={brandInk(row.logo)} />
            <b>{row.share_label}</b>
            <span>{row.name}</span>
          </Reveal>
        );
      })}
    </div>
  );
}

function Row({ row, i }: { row: DeviceBar; i: number }) {
  const c = colourOf(row.logo);
  return (
    <Reveal as="li" delay={staggerAt(0.5, i, 0.12)} className="rwb-dev" data-top={row.top}>
      <span className="rwb-tile" style={{ background: c, color: brandInk(row.logo) }}>
        <BrandLogo id={row.logo} size="1em" color={brandInk(row.logo)} />
      </span>
      {row.top_game ? <RwCover cover={row.top_game} className="rwb-dev-cover" /> : <span className="rwb-dev-cover rwb-dev-nocover" />}
      <span className="rwb-dev-name">
        <b>{row.name}</b>
        {row.top_game && (
          <span>
            {t("Mostly {}", row.top_game.name)}
            {row.top_game_hours_label ? `, ${row.top_game_hours_label}` : ""}
          </span>
        )}
      </span>
      <span className="rwb-dev-hours">
        <b style={{ color: row.top ? "var(--k-ffb347, #ffb347)" : "var(--k-eeeaf7, #eeeaf7)" }}>{row.hours_label}</b>
        <span>{row.source_label}</span>
      </span>
    </Reveal>
  );
}

function Strip({ stores }: { stores: StoreBucket[] }) {
  return (
    <div className="rwb-strip">
      <span className="rwb-sub">{t("By store")}</span>
      <div className="rwb-strip-bar" aria-hidden="true">
        {stores
          .filter((s) => s.hours > 0)
          .map((s, i) => (
            <Reveal key={s.key} kind="growX" delay={staggerAt(0.9, i, 0.1)} className="rwb-strip-seg" style={{ flexGrow: s.hours, background: colourOf(s.logo) } as CSSProperties} />
          ))}
      </div>
      <ul className="rwb-strip-list">
        {stores.map((s, i) => (
          <Reveal key={s.key} as="li" delay={staggerAt(1.0, i, 0.1)} className="rwb-store">
            <span className="rwb-store-tile" style={{ boxShadow: `inset 0 0 0 1.5px ${colourOf(s.logo)}` }}>
              <BrandLogo id={s.logo} size="1em" color={colourOf(s.logo)} />
            </span>
            <span className="rwb-store-text">
              <b>{s.name}</b>
              <span>{s.hours_label}</span>
              {s.owned_games !== null && <span>{tp(s.owned_games, "{} game", "{} games")}</span>}
            </span>
          </Reveal>
        ))}
      </ul>
    </div>
  );
}

export function Devices({ chapter, body }: BodyProps<"devices">) {
  const total = hoursText(body.rows.reduce((sum, r) => sum + r.hours, 0));
  return (
    <div className="rwa rwb-dv">
      <div className="rwb-dv-head">
        <Reveal as="span" className="rwa-kick">
          {chapter.kicker}
        </Reveal>
        <Reveal as="h2" delay={0.1} className="rwb-dv-title">
          {chapter.headline}
        </Reveal>
        <Reveal as="p" delay={0.3} className="rwb-dv-line">
          {body.line}
        </Reveal>
        <Reveal as="p" delay={0.4} className="rwb-dv-total">
          <span className="rwb-total">{total}</span> {t("in all")}
        </Reveal>
      </div>
      <div className="rwb-dv-pie">
        <Pie rows={body.rows} />
      </div>
      <div className="rwb-dv-side">
        <span className="rwb-sub">{t("By device")}</span>
        <ul className="rwb-dev-list">
          {body.rows.map((r, i) => (
            <Row key={`${r.name}-${i}`} row={r} i={i} />
          ))}
        </ul>
        {body.store_strip.length > 0 && <Strip stores={body.store_strip} />}
      </div>
    </div>
  );
}

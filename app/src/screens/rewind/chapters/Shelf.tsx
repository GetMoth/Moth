import { Fragment, type CSSProperties } from "react";
import type { ShelfCell } from "../../../bindings/ShelfCell";
import { MothHost, RwCover } from "../parts";
import { Reveal } from "../reveal";
import { staggerAt } from "../revealUtil";
import type { BodyProps } from "../types";
import { t } from "../../../i18n/t";

function Cell({ cell, base, label }: { cell: ShelfCell; base: number; label: string }) {
  const more = Math.max(0, cell.count - cell.covers.length);
  return (
    <div className="rwb-cell" data-lit={cell.lit} data-empty={cell.count === 0} role="group" aria-label={t("{}: {}", label, cell.count)}>
      {cell.lit && <MothHost n={14} size={1.5} pad={48} after={base + 0.6} />}
      <Reveal delay={base} className="rwb-cell-body">
        <span className="rwb-cell-n">{cell.count}</span>
        <ul className="rwb-cell-covers">
          {cell.covers.map((c) => (
            <li key={c.cover.appid}>
              <RwCover cover={c.cover} className="rwb-cell-cover" />
              {c.note && <span className="rwb-cell-note">{c.note}</span>}
            </li>
          ))}
          {more > 0 && <li className="rwb-cell-more">+{more}</li>}
        </ul>
      </Reveal>
    </div>
  );
}

export function Shelf({ chapter, body }: BodyProps<"shelf">) {
  return (
    <div className="rwa rwb-sh">
      <div className="rwb-sh-head">
        <Reveal as="span" className="rwa-kick">
          {chapter.kicker}
        </Reveal>
        <Reveal as="h2" delay={0.1} className="rwb-sh-title">
          {chapter.headline}
        </Reveal>
      </div>
      <div className="rwb-sh-grid" role="group" aria-label={chapter.label}>
        <span className="rwb-sh-corner" />
        <Reveal as="span" delay={0.2} className="rwb-sh-col">
          <i aria-hidden="true" data-solid />
          {body.added_label}
        </Reveal>
        <Reveal as="span" delay={0.25} className="rwb-sh-col">
          <i aria-hidden="true" />
          {body.owned_label}
        </Reveal>
        {body.rows.map((r, i) => {
          const base = staggerAt(0.35, i, 0.25);
          return (
            <Fragment key={r.key}>
              <Reveal as="span" delay={base} className="rwb-sh-row">
                {r.label}
              </Reveal>
              <Cell cell={r.added} base={base} label={t("{}, {}", r.label, body.added_label)} />
              <Cell cell={r.owned} base={base + 0.1} label={t("{}, {}", r.label, body.owned_label)} />
            </Fragment>
          );
        })}
      </div>
      <Reveal as="p" delay={1.3} className="rwb-sh-line" style={{ "--k": 1 } as CSSProperties}>
        {body.line}
      </Reveal>
      <Reveal as="p" delay={1.5} className="rwb-sh-note">
        {body.note}
      </Reveal>
    </div>
  );
}

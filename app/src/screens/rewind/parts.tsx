import { useMemo, type CSSProperties, type ReactNode } from "react";
import type { CoverRef } from "../../bindings/CoverRef";
import type { RewindChapter } from "../../bindings/RewindChapter";
import type { TextPart } from "../../bindings/TextPart";
import { coverImage } from "../../components/coverImage";
import { cx } from "../../components/cx";
import { COUNT_UP_MS, CountUp, MothSwarm } from "../../fx";
import { useThemeSpec } from "../../themes";
import { splitLabel } from "./partsUtil";
import { Reveal } from "./reveal";
import { useAfter } from "./revealUtil";

export function Kicker({ text, d = 0 }: { text: string; d?: number }) {
  return (
    <Reveal as="span" delay={d} className="rw-kick">
      {text}
    </Reveal>
  );
}

export function Heading({ chapter }: { chapter: RewindChapter }) {
  return (
    <>
      <Kicker text={chapter.kicker} />
      <Reveal as="h2" delay={0.1} className="rw-h2">
        {chapter.headline}
      </Reveal>
    </>
  );
}

export function Line({ parts, d = 0.6, className }: { parts: TextPart[] | string; d?: number; className?: string }) {
  const runs = typeof parts === "string" ? [{ text: parts, mono: false }] : parts;
  return (
    <Reveal as="p" delay={d} className={cx("rw-line", className)}>
      {runs.map((p, i) => (p.mono ? <span key={i} className="rw-mono-run">{p.text}</span> : p.text))}
    </Reveal>
  );
}

export function RwCover({ cover, className, style, children }: { cover: CoverRef; className?: string; style?: CSSProperties; children?: ReactNode }) {
  return (
    <span className={cx("rw-cover", className)} title={cover.name} style={{ backgroundImage: coverImage(cover.name, cover.appid), ...style }}>
      {children}
    </span>
  );
}

/** A box that never animates, so the moths circle the lit element's final size. Its parent must be positioned and must not open a stacking context, or the moths would land over the cover. */
export function MothHost({ after = 0, n = 10, size = 1.4, pad = 40, rgb }: { after?: number; n?: number; size?: number; pad?: number; rgb?: string }) {
  const due = useAfter(after);
  const framed = useThemeSpec().rewindFx === "frame";
  const on = due && !framed;
  return (
    <span aria-hidden="true" className="rwa-host">
      {on && <MothSwarm n={n} size={size} pad={pad} rgb={rgb} behind />}
    </span>
  );
}

/** "85.3h": the figure counts up with its own decimals and the unit stays put. The label is read once, as written. */
export function CountedLabel({ label, replayKey }: { label: string; replayKey?: number }) {
  const parts = useMemo(() => splitLabel(label), [label]);
  const scale = 10 ** (parts?.decimals ?? 0);
  const decimals = parts?.decimals ?? 0;
  const format = useMemo(() => (n: number) => (n / scale).toFixed(decimals), [scale, decimals]);
  if (!parts) return <span className="rwa-sr">{label}</span>;
  return (
    <>
      <span className="rwa-sr">{label}</span>
      <span aria-hidden="true" className="rwa-count">
        <CountUp to={Math.round(parts.value * scale)} dur={COUNT_UP_MS} format={format} replayKey={replayKey} />
      </span>
      {parts.unit && (
        <span aria-hidden="true" className="rwa-count-unit">
          {parts.unit}
        </span>
      )}
    </>
  );
}

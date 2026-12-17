import { useCallback, useEffect, useId, useRef, useState } from "react";
import { useApi } from "../../api";
import { messageOf } from "../../api/errors";
import type { OptionRow } from "../../bindings/OptionRow";
import type { PackStatus } from "../../bindings/PackStatus";
import { useToast } from "../../components/toast-context";
import { loadPacks } from "../../themes/loadPacks";
import { Button } from "../../components/Button";
import { Icon } from "../../components/Icon";
import { t } from "../../i18n/t";
import { ThemePreview } from "./ThemePreview";
import { hasPreview } from "./previewFiles";

type Pick = (key: string, value: string) => void;
type Option = OptionRow["options"][number];

const shut = (o: Option) => o.licence?.state === "locked" || o.licence?.state === "expired";

/** Each held theme's pack state, refreshed when the backend says themes changed (a pack re-downloaded by itself). */
function usePackStatus(): [Record<string, PackStatus>, () => void] {
  const api = useApi();
  const [status, setStatus] = useState<Record<string, PackStatus>>({});
  const read = useCallback(() => {
    void api.listLicences().then(
      (held) => {
        const out: Record<string, PackStatus> = {};
        for (const l of held) l.packs.forEach((id, i) => (out[id] = out[id] === "ready" ? "ready" : (l.pack_status[i] ?? "missing")));
        setStatus(out);
      },
      () => setStatus({}),
    );
  }, [api]);
  useEffect(() => {
    read();
    return api.onDataChanged((c) => c.areas.includes("themes") && read());
  }, [api, read]);
  return [status, read];
}

const PACK_ICON: Partial<Record<PackStatus, string>> = { outdated: "arrows-clockwise", newer: "arrow-circle-up", unverified: "warning-circle", refused: "warning-circle" };

function packLine(s: PackStatus | undefined): string | null {
  if (s === "outdated") return t("Updating this theme…");
  if (s === "newer") return t("Update Moth to use this theme.");
  if (s === "unverified") return t("This theme file couldn't be verified.");
  if (s === "refused") return t("This theme file couldn't be opened.");
  return null;
}

/** Settings' themes as one scrolling line of collection cards: each theme's game card with its effect. */
export function ThemeDeck({ row, onPick }: { row: OptionRow; onPick: Pick }) {
  const name = useId();
  const deck = useRef<HTMLDivElement>(null);
  const [hot, setHot] = useState<string | null>(null);
  const [ends, setEnds] = useState({ start: true, end: true });
  const cool = (value: string) => setHot((h) => (h === value ? null : h));
  const shown = row.options.find((o) => o.value === hot) ?? row.options.find((o) => o.on);
  const api = useApi();
  const toast = useToast();
  const [packs, reread] = usePackStatus();
  const [fetching, setFetching] = useState(false);
  const pack = shown ? packs[shown.value] : undefined;
  const fetchAgain = async () => {
    setFetching(true);
    try {
      const done = await api.downloadThemePacks();
      if (done.failed.length && done.message) toast(done.message);
      await loadPacks(api);
    } catch (e) {
      toast(messageOf(e));
    } finally {
      setFetching(false);
      reread();
    }
  };

  const edges = () => {
    const el = deck.current;
    if (el) setEnds({ start: el.scrollLeft < 4, end: el.scrollLeft + el.clientWidth > el.scrollWidth - 4 });
  };

  useEffect(() => {
    const el = deck.current;
    if (!el) return undefined;
    const on = el.querySelector<HTMLElement>(".th-cc:has(input:checked)");
    if (on) el.scrollLeft = Math.max(0, on.offsetLeft - el.clientWidth / 2 + on.offsetWidth / 2);
    edges();
    const wheel = (e: WheelEvent) => {
      if (Math.abs(e.deltaY) <= Math.abs(e.deltaX)) return;
      const room = e.deltaY > 0 ? el.scrollWidth - el.clientWidth - el.scrollLeft : el.scrollLeft;
      if (room < 2) return;
      e.preventDefault();
      el.scrollLeft += e.deltaY;
    };
    const resize = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(edges);
    resize?.observe(el);
    el.addEventListener("wheel", wheel, { passive: false });
    return () => {
      el.removeEventListener("wheel", wheel);
      resize?.disconnect();
    };
  }, []);

  const move = (dir: number) => {
    const el = deck.current;
    if (!el) return;
    const sign = getComputedStyle(el).direction === "rtl" ? -1 : 1;
    el.scrollBy({ left: sign * dir * el.clientWidth * 0.8, behavior: "smooth" });
  };

  return (
    <div className="th-deck-wrap">
      <div className="th-deck-row" data-start={ends.start ? "" : undefined} data-end={ends.end ? "" : undefined}>
        <Button variant="secondary" iconOnly icon="caret-left" aria-label={t("Back")} className="th-deck-nav" data-side="start" tabIndex={-1} onClick={() => move(-1)} />
        <div ref={deck} role="radiogroup" aria-label={row.label} className="th-deck" onScroll={edges}>
          {row.options.map((o) => {
            const locked = shut(o);
            return (
              <label key={o.value} className="th-cc" data-card={o.value} data-licence={o.licence?.state} data-pack={packs[o.value] !== "ready" ? packs[o.value] : undefined} onPointerEnter={() => setHot(o.value)} onPointerLeave={() => cool(o.value)} onFocus={() => setHot(o.value)} onBlur={() => cool(o.value)}>
                <input type="radio" name={name} value={o.value} checked={o.on} disabled={locked} onChange={() => !locked && onPick(row.key, o.value)} />
                <span className="th-cc-art">
                  {hasPreview(o.value) ? <ThemePreview theme={o.value} playing={o.on || hot === o.value} locked={locked} /> : <span className="st-card-prev" aria-hidden="true" />}
                </span>
                <span className="th-cc-name">
                  {o.on && <Icon name="check" size={14} />}
                  {o.label}
                  {PACK_ICON[packs[o.value] ?? "ready"] && <Icon name={PACK_ICON[packs[o.value] ?? "ready"]!} size={14} className="th-cc-pack" />}
                </span>
              </label>
            );
          })}
        </div>
        <Button variant="secondary" iconOnly icon="caret-right" aria-label={t("Next")} className="th-deck-nav" data-side="end" tabIndex={-1} onClick={() => move(1)} />
      </div>
      {shown && (
        <p className="th-deck-now" aria-live="polite">
          <b>{shown.label}</b>
          {shown.hint && <span className="th-deck-hint">{shown.hint}</span>}
          {shown.status && <span className="st-card-status">{shown.status}</span>}
          {packLine(pack) && (
            <span className="th-deck-pack" data-pack={pack}>
              {packLine(pack)}
              {(pack === "outdated" || pack === "unverified" || pack === "refused") && (
                <Button size="sm" variant="ghost" icon="download-simple" disabled={fetching} onClick={() => void fetchAgain()}>
                  {t("Download again")}
                </Button>
              )}
            </span>
          )}
        </p>
      )}
    </div>
  );
}

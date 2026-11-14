import { Fragment, useId, type ReactNode } from "react";
import type { OptionGroup } from "../../bindings/OptionGroup";
import type { OptionRow } from "../../bindings/OptionRow";
import { SegmentedControl } from "../../components/SegmentedControl";
import { Switch } from "../../components/Switch";
import { usePerfTier } from "../../fx/perf";
import { Icon } from "../../components/Icon";
import { DeviceChip } from "./DeviceChip";
import { LanguageButton } from "./LanguagePicker";
import { Section } from "./Section";
import { t } from "../../i18n/t";

const STILLS: Record<string, string> = Object.fromEntries(
  Object.entries(import.meta.glob<string>("../../themes/stills/*.webp", { eager: true, query: "?url", import: "default" })).map(([path, url]) => [path.replace(/^.*\/|\.webp$/g, ""), url]),
);

type Pick = (key: string, value: string) => void;
type Act = (command: string) => void;


function Cards({ row, onPick }: { row: OptionRow; onPick: Pick }) {
  const name = useId();
  return (
    <div role="radiogroup" aria-label={row.label} className="st-cards">
      {row.options.map((o) => {
        const state = o.licence?.state;
        const shut = state === "locked" || state === "expired";
        return (
        <label key={o.value} className="st-card" data-card={o.value} data-licence={state}>
          <input type="radio" name={name} value={o.value} checked={o.on} disabled={shut} onChange={() => !shut && onPick(row.key, o.value)} />
          {STILLS[o.value] ? (
            <span className="st-card-prev" data-still="" aria-hidden="true">
              <img src={STILLS[o.value]} alt="" loading="lazy" decoding="async" draggable={false} />
              {shut && (
                <span className="st-card-lock">
                  <Icon name="lock-simple" size={14} />
                </span>
              )}
            </span>
          ) : (
            <span className="st-card-prev" aria-hidden="true">
              <span className="st-card-pan">
                <span className="st-card-line" />
                <span className="st-card-bars"><i /><i /><i /><i /></span>
              </span>
              <span className="st-card-btn" />
            </span>
          )}
          <span className="st-card-name">
            {o.on && <Icon name="check" size={16} />}
            {shut && <Icon name="lock-simple" size={16} />}
            {o.label}
          </span>
          {o.status && <span className="st-card-status">{o.status}</span>}
          {o.hint && <span className="st-card-hint">{o.hint}</span>}
        </label>
        );
      })}
    </div>
  );
}

function Control({ row, onPick }: { row: OptionRow; onPick: Pick }) {
  if (row.kind === "cards") return <Cards row={row} onPick={onPick} />;
  if (row.kind === "list") return <LanguageButton row={row} onPick={onPick} />;
  if (row.kind === "switch") {
    const on = row.options.find((o) => o.value === "on")?.on ?? false;
    return <Switch checked={on} label={row.label} onChange={(next) => onPick(row.key, next ? "on" : "off")} />;
  }
  const current = row.options.find((o) => o.on)?.value ?? "";
  return <SegmentedControl label={row.label} value={current} options={row.options} onChange={(v) => onPick(row.key, v)} list />;
}

/** On Auto, the Effects row says which tier Auto picked on this computer (labels are Rust's options). */
function AutoTier({ row }: { row: OptionRow }) {
  const tier = usePerfTier();
  const label = row.options.find((o) => o.value === tier)?.label ?? tier;
  return <span className="st-row-sub" data-testid="effects-now">{t("Right now: {}.", label)}</span>;
}

function Row({ row, onPick, onAct }: { row: OptionRow; onPick: Pick; onAct: Act }) {
  const autoEffects = row.key === "effects" && row.options.find((o) => o.on)?.value === "auto";
  return (
    <div className="st-row" data-option={row.key} data-kind={row.kind}>
      <span className="st-row-text">
        {row.device_only ? (
          <span className="st-row-head">
            <span className="st-row-label">{row.label}</span>
            <DeviceChip />
          </span>
        ) : (
          <span className="st-row-label">{row.label}</span>
        )}
        <span className="st-row-sub">{row.sub}</span>
        {autoEffects && <AutoTier row={row} />}
        {row.inert_note && (
          <span className="st-row-inert" data-testid={`inert-${row.key}`}>
            {row.inert_note}
          </span>
        )}
        {row.alert && (
          <span className="st-row-inert" role="status" data-testid={`alert-${row.key}`}>
            {row.alert.text}
            {row.alert.action && (
              <button type="button" className="st-link" onClick={() => onAct(row.alert?.action ?? "")}>
                {row.alert.action_label ?? t("Fix")}
              </button>
            )}
          </span>
        )}
      </span>
      <Control row={row} onPick={onPick} />
    </div>
  );
}

export function OptionGroupSection({ group, onPick, onAct, extra, after }: { group: OptionGroup; onPick: Pick; onAct: Act; extra?: ReactNode; after?: Record<string, ReactNode> }) {
  return (
    <Section head={{ id: group.id, title: group.title }}>
      {group.rows.map((r) => (
        <Fragment key={r.key}>
          <Row row={r} onPick={onPick} onAct={onAct} />
          {after?.[r.key]}
        </Fragment>
      ))}
      {extra}
    </Section>
  );
}

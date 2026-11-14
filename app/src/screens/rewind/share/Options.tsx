import { Switch } from "../../../components/Switch";
import type { Choice as Choice_ } from "../../../bindings/Choice";
import type { ShareLead } from "../../../bindings/ShareLead";
import type { ShareCopy } from "../../../bindings/ShareCopy";
import { t } from "../../../i18n/t";
import { shareLabels } from "./labels";
import { useThemeSpec } from "../../../themes";
import { shapeLabels, cardStyle, isLook, isShape, type Look, type Shape } from "./theme";

type Choice<K extends string> = { label: string; items: ReadonlyArray<readonly [K, string, string?]>; value: K; onPick: (k: K) => void; swatch?: (k: K) => string };

function ChoiceRow<K extends string>({ label, items, value, onPick, swatch }: Choice<K>) {
  return (
    <div className="rw-opt" role="group" aria-label={label}>
      <span>{label}</span>
      <div>
        {items.map(([key, text, size]) => (
          <button key={key} type="button" className="rw-choice" aria-pressed={value === key} onClick={() => onPick(key)}>
            {swatch && <i style={{ background: swatch(key) }} />}
            {text}
            {size && <small>{size}</small>}
          </button>
        ))}
      </div>
    </div>
  );
}

function pairs<K extends string>(choices: Choice_[], is: (k: string) => k is K): ReadonlyArray<readonly [K, string]> {
  return choices.flatMap((c) => (is(c.key) ? [[c.key, c.label] as const] : []));
}

export type OptionsProps = {
  copy: ShareCopy;
  look: Look;
  shape: Shape;
  lead: string;
  leads: ShareLead[];
  showName: boolean;
  handle: string | null;
  onLook: (l: Look) => void;
  onShape: (s: Shape) => void;
  onLead: (k: string) => void;
  onShowName: (on: boolean) => void;
};

/** Look, Lead with and Show my name: inline on wide screens, the contents of the Customise sheet on a phone. */
export function Customise(p: OptionsProps) {
  const c = p.copy;
  const themeId = useThemeSpec().id;
  const looks = cardStyle(themeId).looks;
  const lookNames = c.theme_looks.find((x) => x.theme === themeId)?.looks ?? c.looks;
  const label = p.handle ? t("{}, @{}", shareLabels().showName, p.handle) : shareLabels().showName;
  return (
    <>
      <ChoiceRow label={c.look} items={pairs(lookNames, isLook)} value={p.look} onPick={p.onLook} swatch={(k) => looks[k].swatch} />
      <ChoiceRow label={c.lead_with} items={p.leads.map((l) => [l.key, l.label] as const)} value={p.lead} onPick={p.onLead} />
      <div className="rw-switch-row">
        <span>{label}</span>
        <Switch checked={p.showName} onChange={p.onShowName} label={shareLabels().showName} />
      </div>
    </>
  );
}

export function Sizes({ copy, shape, onShape }: { copy: ShareCopy; shape: Shape; onShape: (s: Shape) => void }) {
  const items = copy.shapes.flatMap((c) => (isShape(c.key) ? [[c.key, shapeLabels()[c.key].name, shapeLabels()[c.key].size] as const] : []));
  return <ChoiceRow label={shareLabels().forSize} items={items} value={shape} onPick={onShape} />;
}

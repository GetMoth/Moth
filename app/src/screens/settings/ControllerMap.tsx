import { Icon } from "../../components/Icon";
import { PadGlyph } from "../../pad/glyphs";
import { type GlyphSet } from "../../pad/identify";
import { usePad } from "../../pad/padContext";
import type { PromptButton } from "../../pad/prompts";
import { Section } from "./Section";
import { t } from "../../i18n/t";

const map = (): ReadonlyArray<readonly [PromptButton, PromptButton | null, string]> => [
  ["dpad", null, t("Move focus. Rows keep the focused item in the second slot.")],
  ["a", null, t("Select. Play on a focused cover.")],
  ["b", null, t("Back one step, close a dialog. Never quits Moth; does nothing on Tonight.")],
  ["x", null, t("Add to or remove from Up next. Hold for select mode.")],
  ["y", null, t("Filters and search on Library. Log missed time everywhere else.")],
  ["lb", "rb", t("Previous / next page: Tonight · Library · Year")],
  ["lt", "rt", t("Previous / next tab or row. Page jump in grids. Time on Tonight.")],
  ["rs", null, t("Scroll long content: Year charts, the game card.")],
  ["menu", null, t("Command list and Settings.")],
  ["view", null, t("Needs you inbox. Undo while a toast is showing.")],
];

const tonight = (): ReadonlyArray<readonly [PromptButton, string]> => [
  ["a", t("Play")],
  ["x", t("Up next")],
  ["y", t("Log missed time")],
  ["lt", t("Less time")],
  ["rt", t("More time")],
  ["rb", t("Library")],
];

const desktop = (): ReadonlyArray<readonly [string, string]> => [
  [t("Game card as a side sheet"), t("Full-screen game card, B returns to the cover you came from")],
  [t("Hover controls on Up next (earlier, later, remove)"), t("X on a queued cover opens a short list: Move earlier, Move later, Remove")],
  [t("Drag to reorder Up next"), t("Move mode from that list: ← → carries the cover, A drops it")],
  [t("Checkbox on hover for bulk select"), t("Hold X, or Select from the Menu, then A ticks covers")],
  [t("Date pickers (Log missed time, Finish by)"), t("A row of days, and week chips for Finish by")],
  [t("Typing in search and New shelf"), t("On-screen keyboard; Steam + X opens the Deck's own")],
  [t("⌘K command palette"), t("Menu opens the same list of actions, D-pad to choose")],
  [t("Chart tooltips on hover"), t("D-pad steps through bars and days; the value shows in the key figure")],
  [t("Store sign-in in a browser tab"), t("\"Finish on your computer\": QR code and a short link")],
  [t("Small hit areas and dense grids"), t("6 covers a row on TV, 5 on the Deck, every target at least 64px")],
];

const focus = (): ReadonlyArray<string> => [
  t("Focus starts on the most likely action: Play on the top pick, Pause while recording, the first cover on Library."),
  t("Each page remembers where focus was. LB/RB back to it lands on the same cover."),
  t("Data refreshes never move focus. If the focused game leaves a row, focus goes to its neighbour."),
  t("B always goes back one step. Nothing traps focus; dialogs keep focus inside until closed."),
  t("Reduce motion: no lift, the ring only."),
];

const SETS: ReadonlyArray<readonly [GlyphSet, string]> = [
  ["xbox", "Xbox"],
  ["playstation", "PlayStation"],
  ["deck", "Steam Deck"],
  ["switch", "Nintendo Switch"],
];

export function ControllerMap() {
  const { glyphs } = usePad();
  return (
    <div className="st-pad-cols">
      <Section head={{ id: "controller-map", title: t("Controller map"), description: t("The same buttons do the same thing on every page. The prompt bar at the bottom says what they do here. It hides when the mouse or keyboard is used, and comes back on the next controller press.") }}>
        <ul className="st-pad-map">
          {map().map(([button, pair, what]) => (
            <li key={button} className="st-pad-map-row">
              <PadGlyph button={button} set={glyphs} />
              {pair && <PadGlyph button={pair} set={glyphs} />}
              <span>{what}</span>
            </li>
          ))}
        </ul>
      </Section>
      <Section head={{ id: "controller-sets", title: t("The prompt bar on Tonight"), description: t("Glyphs are neutral pills in every set: amber stays for \"now\". Switch keeps Nintendo's positions, so the confirm button is A on the right and Moth's X action moves to Y.") }}>
        <ul className="st-pad-sets">
          {SETS.map(([set, name]) => (
            <li key={set} className="st-pad-set" aria-current={set === glyphs ? "true" : undefined}>
              <span className="st-pad-set-name">{name}</span>
              <span className="st-pad-set-keys">
                {tonight().map(([button, what]) => (
                  <span key={button} className="st-pad-set-key">
                    <PadGlyph button={button} set={set} />
                    <span>{what}</span>
                  </span>
                ))}
              </span>
            </li>
          ))}
        </ul>
      </Section>
      <Section head={{ id: "controller-desktop", title: t("From the desktop layout"), description: t("What can't work with a controller, and what replaces it.") }}>
        <ul className="st-pad-swap">
          {desktop().map(([from, to]) => (
            <li key={from}>
              <span>{from}</span>
              <Icon name="arrow-right" size={16} />
              <span>{to}</span>
            </li>
          ))}
        </ul>
      </Section>
      <Section head={{ id: "controller-focus", title: t("Focus"), description: t("How the ring behaves on every page.") }}>
        <ul className="st-pad-focus">
          {focus().map((line) => (
            <li key={line}>{line}</li>
          ))}
        </ul>
      </Section>
    </div>
  );
}

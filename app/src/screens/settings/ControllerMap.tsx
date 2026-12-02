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
  ["b", null, t("Back one step or close a dialog. Does nothing on Plan.")],
  ["x", null, t("Add to or remove from the queue. Hold for select mode.")],
  ["y", null, t("Filters and search on Library, Status on the game card. Log missed play everywhere else.")],
  ["lb", "rb", t("Previous / next page: Plan · Library · Stats")],
  ["lt", "rt", t("Previous / next tab or row. Page jump in grids. Less or more time on Plan.")],
  ["rs", null, t("Scroll long content: Stats charts, the game card.")],
  ["menu", null, t("Command list and Settings.")],
  ["view", null, t("Notifications. Undo while a message is showing.")],
];

const tonight = (): ReadonlyArray<readonly [PromptButton, string]> => [
  ["a", t("Play")],
  ["x", t("Queue")],
  ["y", t("Log missed play")],
  ["lt", t("Less time")],
  ["rt", t("More time")],
  ["rb", t("Library")],
];

const desktop = (): ReadonlyArray<readonly [string, string]> => [
  [t("Game card as a side sheet"), t("Full-screen game card, B returns to the cover you came from")],
  [t("Hover controls on the queue (earlier, later, remove)"), t("X on a queued cover opens a short list: Move earlier, Move later, Move with the D-pad, Remove from queue")],
  [t("Drag to reorder the queue"), t("Choose Move with the D-pad from that list: ← → moves the cover, A places it")],
  [t("Checkbox on hover for bulk select"), t("Hold X, or choose Select games from the Menu, then press A to tick covers")],
  [t("Date pickers (Log missed play, Finish by)"), t("A row of days, and week buttons for Finish by")],
  [t("Typing in search and New list"), t("On-screen keyboard; Steam + X opens the Deck's own")],
  [t("⌘K command palette"), t("Menu opens the same list of actions; choose with the D-pad")],
  [t("Chart tooltips on hover"), t("D-pad steps through bars and days; the value shows in the chart's main number")],
  [t("Store sign-in in a browser tab"), t("\"Finish on your computer\": QR code and a short link")],
  [t("Small hit areas and dense grids"), t("6 covers per row on TV, 5 on Steam Deck, every target at least 64px")],
];

const focus = (): ReadonlyArray<string> => [
  t("Focus starts on the most likely action."),
  t("Each page remembers its focus."),
  t("Refreshes never move focus."),
  t("B goes back one step. Dialogs keep focus until closed."),
  t("Reduce motion: focus ring only."),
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
      <Section head={{ id: "controller-map", title: t("Controller map"), description: t("The prompt bar shows what each button does. It hides on mouse or keyboard use.") }}>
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
      <Section head={{ id: "controller-sets", title: t("The prompt bar on Plan"), description: t("Switch uses Nintendo's layout: confirm is A on the right, and Moth's X action moves to Y.") }}>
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
      <Section head={{ id: "controller-desktop", title: t("From the desktop layout"), description: t("What doesn't work with a controller, and the alternative.") }}>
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
      <Section head={{ id: "controller-focus", title: t("Focus"), description: t("How the focus ring behaves on every page.") }}>
        <ul className="st-pad-focus">
          {focus().map((line) => (
            <li key={line}>{line}</li>
          ))}
        </ul>
      </Section>
    </div>
  );
}

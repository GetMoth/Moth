import { t } from "../i18n/t";
import type { PromptButton } from "./prompts";

export type TonightPromptState = {
  live?: boolean;
  paused?: boolean;
  moving?: boolean;
  /** The focused game is already in Up next, so X takes it out. */
  queued?: boolean;
  /** The focused stop's slot and part (`hero:<id>:pause` is slot "hero", part "pause"); none when focus is not on a stop. */
  slot?: string;
  part?: string;
};

type Row = readonly [PromptButton, string];

const heroA = (): Readonly<Record<string, string>> => ({ play: t("Play"), log: t("Log a session"), stop: t("Stop and save"), swap: t("Not this game?"), discard: t("Remove session") });

function confirmLabel(s: TonightPromptState): string {
  if (s.slot === "hero") return s.part === "pause" ? (s.paused ? t("Resume") : t("Pause")) : (heroA()[s.part ?? ""] ?? t("Select"));
  if (s.slot === "pick" || s.slot === "up") return t("Play");
  return t("Select");
}

const timeButtons = (s: TonightPromptState) => s.slot === "pick" || s.slot === "chips" || (s.slot === "hero" && !s.live);

/** The Tonight bar for the stop that has focus: A names what that stop does, X what X does there; the time buttons show only where the time chips are on the D-pad's path (the chips, a pick, an idle hero). */
export function tonightRows(s: TonightPromptState): ReadonlyArray<Row> {
  if (s.moving) return [["dpad", t("Move")], ["a", t("Drop")], ["b", t("Cancel")]];
  const rows: Row[] = [["a", confirmLabel(s)]];
  if (s.slot === "up") rows.push(["x", t("Move or remove")]);
  else if (s.slot === "hero" || s.slot === "pick") rows.push(["x", s.queued ? t("Remove from Up next") : t("Up next")]);
  rows.push(["y", t("Log missed time")]);
  if (timeButtons(s)) rows.push(["lt", t("Less time")], ["rt", t("More time")]);
  rows.push(["rb", t("Library")]);
  return rows;
}

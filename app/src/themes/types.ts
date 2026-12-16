import type { ArtPalette } from "../brand/art";
import type { MarkPalette } from "../fx/markSprites";
import type { Ink, Look, Stop, Theme } from "../screens/rewind/share/theme";

export type EffectId = "moths" | (string & {});

/** What sits behind Rewind: drifting aurora orbs, or a field of twinkling stars ("r,g,b"; the first is the rare bright one). */
export type Backdrop = { kind: "aurora" } | { kind: "stars"; colors: readonly string[] } | { kind: "none" };

/** What a theme gives the canvas effects, which cannot read CSS variables. Colours are "r,g,b" unless noted. */
export type ThemeSpec = {
  id: string;
  effect: EffectId;
  dust: "drift" | "pull" | "snow" | "none";
  glow: string;
  speck: string;
  mark: MarkPalette;
  sparks: readonly string[];
  bokeh: readonly string[];
  /** Colours for the generated art of games with no cover. */
  art: ArtPalette;
  backdrop: Backdrop;
  /** "frame": in Rewind the effect fills the screen from its edges instead of circling each number and cover. */
  rewindFx?: "frame";
  /** "frame": the effect also grows round the month card's edges, the month in progress being a live thing. */
  yearCardFx?: "frame";
  /** The recap share card's colours; only packs carry one, Night's is built in. */
  card?: PackCard;
  /** A pack's effect code; it only ever runs in the sandboxed effect worker. */
  fxSource?: string;
  /** "aurora": a pack effect draws a sky across the top of every page. */
  sky?: string;
};

export type PackCard = { looks: Record<Look, Theme>; ink: Ink; radius: number; mark: readonly Stop[] };

import type { ReactElement } from "react";
import { Icon } from "../components/Icon";
import { LABELS, type GlyphSet } from "./identify";
import type { PromptButton } from "./prompts";

export type GlyphSize = 24 | 32;

export type PadGlyphProps = { button: PromptButton; set: GlyphSet; size?: GlyphSize; outline?: boolean };

const FACE = ["a", "b", "x", "y"] as const;
type Face = (typeof FACE)[number];
const isFace = (b: PromptButton): b is Face => (FACE as ReadonlyArray<string>).includes(b);

const STICK: Readonly<Record<GlyphSet, string>> = { xbox: "RS", deck: "R", playstation: "R", switch: "R" };

const SHAPE_PATHS: Readonly<Record<Face, ReactElement>> = {
  a: <path d="M5.5 5.5l9 9M14.5 5.5l-9 9" />,
  b: <circle cx="10" cy="10" r="6.2" />,
  x: <rect x="4.2" y="4.2" width="11.6" height="11.6" rx="1" />,
  y: <path d="M10 3.8l6.2 10.8H3.8z" strokeLinejoin="round" />,
};

function Shape({ face }: { face: Face }) {
  return (
    <svg className="pad-glyph-shape" viewBox="0 0 20 20" fill="none" stroke="currentColor" strokeWidth="2.2" strokeLinecap="round" aria-hidden="true">
      {SHAPE_PATHS[face]}
    </svg>
  );
}

function Picture({ button, set }: { button: PromptButton; set: GlyphSet }) {
  if (button === "dpad") return <Icon name="arrows-out-cardinal" />;
  if (button === "left") return <Icon name="arrow-left" />;
  if (button === "right") return <Icon name="arrow-right" />;
  if (button === "rs") return <>{STICK[set]}</>;
  if (button === "menu") return set === "switch" ? <>+</> : <Icon name="list" />;
  if (button === "view") return set === "switch" ? <>−</> : <Icon name="copy" />;
  if (set === "playstation" && isFace(button)) return <Shape face={button} />;
  return <>{LABELS[set][button]}</>;
}

/**
 * One button picture: a neutral light pill in every set (amber stays for "now"). PlayStation draws its face buttons as plain
 * shapes; Switch shows its own labels (confirm A on the east button, Moth's X action as Y). No brand artwork.
 */
export function PadGlyph({ button, set, size = 24, outline = false }: PadGlyphProps) {
  return (
    <span className="pad-glyph" data-button={button} data-set={set} data-size={size} data-outline={outline || undefined} aria-hidden="true">
      <Picture button={button} set={set} />
    </span>
  );
}

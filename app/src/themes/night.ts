import { NIGHT_ART } from "../brand/art";
import { NIGHT_MARK } from "../fx/markSprites";
import type { ThemeSpec } from "./types";

export const night: ThemeSpec = {
  id: "night",
  effect: "moths",
  dust: "drift",
  glow: "255,179,71",
  speck: "#ffd08c",
  mark: NIGHT_MARK,
  sparks: ["255,250,240", "255,208,140", "255,179,71", "231,166,216", "195,174,255"],
  bokeh: ["255,186,100", "255,150,90", "227,143,160", "169,139,255", "143,107,255"],
  art: NIGHT_ART,
  backdrop: { kind: "aurora" },
};

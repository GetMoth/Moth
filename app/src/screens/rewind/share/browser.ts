import { loadPicture } from "./covers";
import type { RenderDeps } from "./canvas";
import { fontBody, FONT_HEAD, FONT_MONO } from "./draw";

const FONTS = [`600 14px Unbounded`, `600 64px Unbounded`, `400 13px "Instrument Sans"`, `500 13px "Instrument Sans"`, `600 15px "Instrument Sans"`, `500 12px "Geist Mono"`, `500 18px "Geist Mono"`, `15px Phosphor`];

/** Waits for the card's faces. Text outside Latin also loads the fallback faces and just the slices its characters need, so a Japanese or Arabic card draws in Noto, not the system font. */
async function fontsReady(text?: string): Promise<void> {
  if (!("fonts" in document)) return;
  await document.fonts.ready;
  await Promise.all(FONTS.map((f) => document.fonts.load(f, "0Aa")));
  if (!text || !/[^\u0020-\u024f\u2000-\u206f\ue000-\uf8ff\s]/.test(text)) return;
  await import("../../../styles/fontsWorld");
  await Promise.all([`600 14px ${FONT_HEAD}`, `500 13px ${fontBody()}`, `500 12px ${FONT_MONO}`].map((f) => document.fonts.load(f, text).catch(() => [])));
}

export const browserDeps: RenderDeps = {
  load: loadPicture,
  fontsReady,
  makeCanvas: (width, height) => {
    const canvas = document.createElement("canvas");
    canvas.width = width;
    canvas.height = height;
    return canvas;
  },
};

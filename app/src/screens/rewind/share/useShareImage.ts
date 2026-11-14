import { useCallback, useMemo, useState } from "react";
import { useApi } from "../../../api";
import { refreshCovers } from "../../../api/covers";
import { useToast } from "../../../components/toast-context";
import { messageOf } from "../../../shell/useUndoable";
import type { ShareCopy } from "../../../bindings/ShareCopy";
import { renderShareImage, ShareRenderError, type RenderDeps, type ShareSpec } from "./canvas";
import { browserDeps } from "./browser";

const slug = (period: string) => period.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "");

/** The words a card image's toasts use: saved, copied, and why a render failed. */
export type CardImageTexts = { saved: string; copied?: string; renderFailed: string; noCanvas: string };

/** Save image and Copy image for any card: `render` draws it on a canvas and the PNG goes to the backend, which opens the dialog. */
export function useCardImage(render: () => Promise<Blob>, fileName: string, texts: CardImageTexts) {
  const api = useApi();
  const toast = useToast();
  const [busy, setBusy] = useState(false);

  const run = useCallback(
    async (send: (png: Blob) => Promise<string | null>): Promise<boolean> => {
      setBusy(true);
      try {
        await refreshCovers(api);
        const message = await send(await render());
        if (message) toast(message);
        return message !== null;
      } catch (e) {
        toast(e instanceof ShareRenderError ? (e.reason === "encode" ? texts.renderFailed : texts.noCanvas) : messageOf(e));
        return false;
      } finally {
        setBusy(false);
      }
    },
    [api, render, toast, texts],
  );

  const save = useCallback(
    () =>
      run(async (png) => {
        const done = await api.saveShareImage(png, fileName);
        return done.saved ? texts.saved : null;
      }),
    [api, run, fileName, texts.saved],
  );

  const share = useCallback(async () => {
    setBusy(true);
    try {
      await refreshCovers(api);
      const png = await render();
      const outcome = await api.shareShareImage(png, fileName);
      if (outcome === "unsupported") {
        const done = await api.saveShareImage(png, fileName);
        if (done.saved) toast(texts.saved);
      }
    } catch (e) {
      toast(e instanceof ShareRenderError ? (e.reason === "encode" ? texts.renderFailed : texts.noCanvas) : messageOf(e));
    } finally {
      setBusy(false);
    }
  }, [api, render, fileName, toast, texts]);

  const copy = useCallback(
    () =>
      run(async (png) => {
        await api.copyShareImage(png);
        return texts.copied ?? texts.saved;
      }),
    [api, run, texts.copied, texts.saved],
  );

  return { busy, save, copy, share };
}

export function useShareImage(spec: ShareSpec, texts: ShareCopy, deps: RenderDeps = browserDeps) {
  const render = useCallback(() => renderShareImage(spec, deps), [spec, deps]);
  const cardTexts = useMemo(() => ({ saved: texts.saved, copied: texts.copied, renderFailed: texts.render_failed, noCanvas: texts.no_canvas }), [texts]);
  return useCardImage(render, `moth-rewind-${slug(spec.period)}`, cardTexts);
}

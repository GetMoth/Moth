import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { FirstRunShareShape } from "../../../bindings/FirstRunShareShape";
import type { FirstRunView } from "../../../bindings/FirstRunView";
import { Button } from "../../../components/Button";
import { Dialog } from "../../../components/Dialog";
import { Switch } from "../../../components/Switch";
import { browserDeps } from "../../rewind/share/browser";
import { loadCover, type Picture } from "../../rewind/share/covers";
import { useCardImage } from "../../rewind/share/useShareImage";
import { drawFirstRunCard, renderFirstRunImage } from "./card";
import { FIRST_RUN_SIZES, MOSAIC_COVERS, firstRunShareSpec, type Who } from "./spec";

export type SharePanelProps = { view: FirstRunView; who: Who; onClose: () => void };

const SHAPES: ReadonlyArray<FirstRunShareShape> = ["portrait", "landscape"];

/** A small preview of the image, drawn by the same code that writes the PNG. */
function Preview({ spec }: { spec: NonNullable<ReturnType<typeof firstRunShareSpec>> }) {
  const ref = useRef<HTMLCanvasElement>(null);
  const { w, h } = FIRST_RUN_SIZES[spec.shape];
  useEffect(() => {
    let live = true;
    const canvas = ref.current;
    const ctx = canvas?.getContext("2d");
    if (!canvas || !ctx) return undefined;
    void Promise.all(spec.covers.slice(0, MOSAIC_COVERS).map((c) => loadCover(c, browserDeps.load))).then((pics: Array<Picture | null>) => {
      if (!live) return;
      ctx.setTransform(1, 0, 0, 1, 0, 0);
      ctx.clearRect(0, 0, canvas.width, canvas.height);
      ctx.scale(canvas.width / w, canvas.height / h);
      drawFirstRunCard(ctx, spec, pics);
    });
    return () => {
      live = false;
    };
  }, [spec, w, h]);
  return <canvas ref={ref} className="fr-share-preview" data-shape={spec.shape} width={w * 2} height={h * 2} role="img" aria-label={spec.title} />;
}

/** Save as image: portrait or landscape, with or without the person's name. Nothing is posted; Rust opens the Save dialog. */
export function SharePanel({ view, who, onClose }: SharePanelProps) {
  const share = view.reveal?.share;
  const [shape, setShape] = useState<FirstRunShareShape>("portrait");
  const [showName, setShowName] = useState(true);
  const spec = useMemo(() => firstRunShareSpec(view, who, shape, showName), [view, who, shape, showName]);
  const texts = useMemo(() => ({ saved: share?.saved ?? "", renderFailed: share?.failed ?? "", noCanvas: share?.failed ?? "" }), [share]);
  const render = useCallback(() => (spec ? renderFirstRunImage(spec, browserDeps) : Promise.reject(new Error("nothing to draw"))), [spec]);
  const { busy, save } = useCardImage(render, "moth-first-run", texts);
  if (!share || !spec) return null;
  const sizes = { portrait: share.portrait_size, landscape: share.landscape_size };
  const labels = { portrait: share.portrait_label, landscape: share.landscape_label };
  const nameLabel = who.handle ? `${share.show_name_label}, @${who.handle}` : share.show_name_label;
  return (
    <Dialog
      title={share.title}
      onClose={onClose}
      className="fr-share"
      actions={
        <>
          <Button variant="ghost" onClick={onClose}>
            {view.stores.back_label}
          </Button>
          <Button variant="primary" icon="download-simple" disabled={busy} onClick={() => void save().then((saved) => saved && onClose())}>
            {share.save_label}
          </Button>
        </>
      }
    >
      <div className="fr-share-body">
        <Preview spec={spec} />
        <div role="group" aria-label={share.title} className="fr-share-shapes">
          {SHAPES.map((s) => (
            <button key={s} type="button" className="fr-share-choice" aria-pressed={shape === s} onClick={() => setShape(s)}>
              {labels[s]}
              <small>{sizes[s]}</small>
            </button>
          ))}
        </div>
        <div className="fr-share-name">
          <span>{nameLabel}</span>
          <Switch checked={showName} onChange={setShowName} label={share.show_name_label} />
        </div>
        <p className="fr-note">{share.footer}</p>
      </div>
    </Dialog>
  );
}

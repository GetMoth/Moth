import { useRef, useState, type CSSProperties, type ReactNode } from "react";
import type { ShareCopy } from "../../../bindings/ShareCopy";
import type { ShareBody } from "../../../bindings/ShareBody";
import { Button } from "../../../components/Button";
import { Icon } from "../../../components/Icon";
import { useFocusTrap } from "../../../components/useFocusTrap";
import { useRewindActions } from "../actions";
import { Heading } from "../parts";
import { delay } from "../partsUtil";
import type { BodyProps } from "../types";
import type { ShareSpec } from "./canvas";
import { shareLabels } from "./labels";
import { Customise, Sizes } from "./Options";
import { ShareCard } from "./ShareCard";
import { NARROW_PX, PHONE_QUERY, SHAPE_SPECS } from "./theme";
import { useMedia } from "./useMedia";
import { useNarrow } from "./useNarrow";
import { useShareImage } from "./useShareImage";
import { useShareOptions } from "./useShareOptions";
import { useThemeSpec } from "../../../themes";

function Nudge({ body }: { body: ShareBody }) {
  const { support } = useRewindActions();
  if (!body.show_nudge) return null;
  return (
    <div className="rw-nudge rw-rise" style={delay(0.6)}>
      <span>
        {body.nudge.map((p, i) => (p.mono ? <span key={i} className="rw-mono-run">{p.text}</span> : p.text))}
      </span>
      <button type="button" onClick={support}>
        <Icon name="heart" fill />
        {body.nudge_cta}
      </button>
    </div>
  );
}

function Actions({ spec, texts, phone, onCustomise }: { spec: ShareSpec; texts: ShareCopy; phone: boolean; onCustomise: () => void }) {
  const { replay } = useRewindActions();
  const { busy, save, copy, share } = useShareImage(spec, texts);
  const saveButton = (
    <Button variant="primary" className="rw-save" icon="download-simple" disabled={busy} onClick={() => void save()}>
      {texts.save_image}
    </Button>
  );
  const shareButton = (
    <Button variant="primary" className="rw-save" icon="share-network" disabled={busy} onClick={() => void share()}>
      {shareLabels().share}
    </Button>
  );
  const more = (
    <>
      {phone && (
        <Button icon="download-simple" disabled={busy} onClick={() => void save()}>
          {texts.save_image}
        </Button>
      )}
      <Button icon="copy" disabled={busy} onClick={() => void copy()}>
        {texts.copy_image}
      </Button>
      <Button variant="ghost" icon="arrow-counter-clockwise" onClick={replay}>
        {texts.watch_again}
      </Button>
    </>
  );
  if (!phone)
    return (
      <div className="rw-actions rw-rise" style={delay(0.45)}>
        {saveButton}
        {more}
      </div>
    );
  return (
    <>
      <div className="rw-bar" data-rw-keep>
        {shareButton}
        <Button icon="sliders-horizontal" className="rw-customise" onClick={onCustomise}>
          {shareLabels().customise}
        </Button>
      </div>
      <div className="rw-actions">{more}</div>
    </>
  );
}

function Sheet({ onClose, children }: { onClose: () => void; children: ReactNode }) {
  const ref = useRef<HTMLDivElement>(null);
  useFocusTrap(ref, onClose, 2);
  return (
    <div className="rw-sheet-wrap" data-rw-keep>
      <div className="rw-sheet-backdrop" data-rw-keep onClick={onClose} />
      <div
        ref={ref}
        className="rw-sheet"
        role="dialog"
        aria-modal="true"
        aria-label={shareLabels().customiseTitle}
        tabIndex={-1}
        data-rw-keep
      >
        <span className="rw-sheet-grip" aria-hidden="true" />
        {children}
        <Button variant="primary" className="rw-sheet-done" onClick={onClose}>
          {shareLabels().done}
        </Button>
      </div>
    </div>
  );
}

const WIDEST = Math.max(...Object.values(SHAPE_SPECS).map((s) => s.width));

export function Share({ view, chapter, body }: BodyProps<"share">) {
  const opts = useShareOptions(body);
  const themeId = useThemeSpec().id;
  const narrow = useNarrow(NARROW_PX);
  const phone = useMedia(PHONE_QUERY);
  const [sheet, setSheet] = useState(false);
  const { lead } = opts;
  if (!lead) return null;
  const spec: ShareSpec = { name: body.name, handle: body.handle, showName: opts.showName, period: body.period_label, lead, look: opts.look, shape: opts.shape, mosaic: opts.mosaic, marks: opts.marks, style: themeId };
  const copy = view.copy.share;
  const controls = <Customise copy={copy} look={opts.look} shape={opts.shape} lead={lead.key} leads={body.leads} showName={opts.showName} handle={body.handle} onLook={opts.setLook} onShape={opts.setShape} onLead={opts.setLeadKey} onShowName={opts.setShowName} />;
  return (
    <div className="rw-wrap rw-share" data-phone={phone}>
      <div className="rw-share-left">
        {!phone && (
          <div className="rw-col rw-gap12">
            <Heading chapter={chapter} />
          </div>
        )}
        <div className="rw-share-opts rw-rise" style={delay(0.2)}>
          {!phone && controls}
          <Sizes copy={copy} shape={opts.shape} onShape={opts.setShape} />
        </div>
        <Actions spec={spec} texts={copy} phone={phone} onCustomise={() => setSheet(true)} />
        <span className="rw-note rw-rise" style={delay(0.55)}>
          {body.note}
        </span>
      </div>
      <div className="rw-share-card rw-pop" data-shape={opts.shape} style={{ "--rw-widest": `${WIDEST}px`, "--rw-card-w": `${SHAPE_SPECS[opts.shape].width}px`, ...delay(0.1) } as CSSProperties}>
        <ShareCard name={body.name} handle={body.handle} showName={opts.showName} period={body.period_label} lead={lead} look={opts.look} shape={opts.shape} mosaic={opts.mosaic} marks={opts.marks} narrow={narrow} />
      </div>
      <Nudge body={body} />
      {phone && sheet && <Sheet onClose={() => setSheet(false)}>{controls}</Sheet>}
    </div>
  );
}

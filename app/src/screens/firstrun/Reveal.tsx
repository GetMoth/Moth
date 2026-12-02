import { useMemo, useState } from "react";
import type { FirstRunCopy } from "../../bindings/FirstRunCopy";
import type { FirstRunView } from "../../bindings/FirstRunView";
import { Button } from "../../components/Button";
import { CoverArt } from "../../components/CoverArt";
import { Icon } from "../../components/Icon";
import { MothSwarm } from "../../fx";
import { LogoMark } from "../../shell/LogoMark";
import { Dots } from "./parts";
import { SharePanel } from "./share/SharePanel";
import { useFocusOnEnter, useLocalProfile } from "./useLocalProfile";

export type RevealProps = { copy: FirstRunCopy; view: FirstRunView; onBack: () => void; onNext: () => void };

/**
 * Frame 1e. The opaque card sits over a plain gradient layer, so the 1.5px wing-gradient edge is just the layer showing
 * around the card: no mask, nothing animated on the edge. The most played game on the right is the one lit element. Save as
 * image opens the share panel.
 */
export function Reveal({ copy, view, onBack, onNext }: RevealProps) {
  const r = view.reveal;
  const primary = useFocusOnEnter<HTMLButtonElement>();
  const profile = useLocalProfile();
  const [saving, setSaving] = useState(false);
  const who = useMemo(() => ({ name: profile?.name ?? "", handle: profile?.handle || null }), [profile?.name, profile?.handle]);
  if (!r) return null;
  const lit = r.lit;
  return (
    <>
      <Dots copy={copy} step="reveal" />
      {r.note && (
        <div className="fr-reveal-note">
          <Icon name="cloud-slash" />
          {r.note}
        </div>
      )}
      <section className="fr-foilcard" aria-label={r.title}>
        <div className="fr-foilcard-in">
          <div className="fr-reveal-main">
            <div className="fr-reveal-kicker">
              <LogoMark size={26} />
              <span>{r.title}</span>
            </div>
            <div className="fr-reveal-big">
              <div className="fr-reveal-bignum">
                <h2 className="fr-bignum" aria-label={r.big}>
                  <span aria-hidden="true">{r.big_number}</span>
                </h2>
                <span className="fr-bigunit" aria-hidden="true">
                  {r.big_unit}
                </span>
              </div>
              <p className="fr-reveal-sub">{r.sub}</p>
            </div>
            <ul className="fr-stats" data-count={r.stats.length}>
              {r.stats.map((s, i) => (
                <li key={`${s.kind}-${i}`} data-tone={s.tone} data-kind={s.kind}>
                  <span className="fr-stat-head">
                    <span className="fr-stat-n">{s.value}</span>
                    <span className="fr-stat-l">{s.label}</span>
                  </span>
                  <span className="fr-stat-s">{s.source}</span>
                </li>
              ))}
            </ul>
            <p className="fr-pace">{r.pace}</p>
            <div className="fr-reveal-actions">
              <Button ref={primary} variant="primary" className="fr-primary" onClick={onNext}>
                {r.primary}
                <Icon name="arrow-right" />
              </Button>
              <Button variant="secondary" className="fr-secondary" icon="share-network" onClick={() => setSaving(true)}>
                {r.save_label}
              </Button>
              <Button variant="ghost" className="fr-quiet" onClick={onBack}>
                {view.stores.back_label}
              </Button>
            </div>
          </div>
          {lit && (
            <div className="fr-reveal-lit">
              <div className="fr-litcover">
                <span className="fr-litcover-glow" aria-hidden="true" />
                <MothSwarm n={12} size={1.5} pad={42} behind over />
                <span className="fr-litcover-art" role="img" aria-label={lit.name}>
                  <CoverArt name={lit.name} appid={lit.appid} />
                </span>
              </div>
              <div className="fr-lit-text-block">
                <span className="fr-lit-kicker">{lit.kicker}</span>
                <span className="fr-lit-name">{lit.name}</span>
                {lit.line && <span className="fr-lit-line">{lit.line}</span>}
              </div>
            </div>
          )}
        </div>
      </section>
      {saving && <SharePanel view={view} who={who} onClose={() => setSaving(false)} />}
    </>
  );
}

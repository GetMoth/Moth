import { useState } from "react";
import type { FirstRunCopy } from "../../bindings/FirstRunCopy";
import { Button } from "../../components/Button";
import { Icon } from "../../components/Icon";
import { Dust, DotForm } from "../../fx";
import { LogoMark } from "../../shell/LogoMark";
import { PairFlow } from "../pairing/PairFlow";
import { Dots } from "./parts";
import { useFocusOnEnter } from "./useLocalProfile";
import { t } from "../../i18n/t";
import "../../styles/firstrun-join.css";

/** `paired`: a device is paired already (setup was closed after pairing), so "I already use Moth" goes straight to its library. */
export type HelloProps = { copy: FirstRunCopy; paired?: boolean; onNext: () => void; onJoined: () => void };

/** Frame 1a: the headline, the one local-first line, and the Moth mark built by moths as the single moth effect. */
export function Hello({ copy, paired = false, onNext, onJoined }: HelloProps) {
  const { hello } = copy;
  const primary = useFocusOnEnter<HTMLButtonElement>();
  const [pairing, setPairing] = useState(false);
  return (
    <>
      <Dust n={46} />
      <div className="fr-col">
        <Dots copy={copy} step="hello" />
        <div className="fr-text">
          <span className="fr-wordmark">
            <LogoMark size={30} />
            moth
          </span>
          <h1 className="fr-h1">
            {hello.headline_top}
            <br />
            <span className="fr-lit-text">{hello.headline_lit}</span>
          </h1>
          <p className="fr-body fr-body-lg">{hello.body}</p>
          <span className="fr-local">
            <Icon name="lock-simple" />
            {hello.local_line}
          </span>
        </div>
        <div className="fr-actions fr-actions-start">
          <Button ref={primary} variant="primary" className="fr-primary" onClick={onNext}>
            {hello.primary}
            <Icon name="arrow-right" />
          </Button>
          <Button variant="secondary" className="fj-second" icon="devices" onClick={() => (paired ? onJoined() : setPairing(true))}>
            {t("I already use Moth")}
          </Button>
        </div>
      </div>
      <div className="fr-side fr-side-mark">
        <div className="fr-halo" aria-hidden="true" />
        <div className="fr-mark">
          <DotForm spec gap={6} across={72} label={t("The Moth logo, drawn with moths. Click to animate it.")} />
        </div>
      </div>
      {pairing && <PairFlow onPaired={onJoined} onClose={() => setPairing(false)} />}
    </>
  );
}

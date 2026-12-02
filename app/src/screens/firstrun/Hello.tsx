import type { FirstRunCopy } from "../../bindings/FirstRunCopy";
import { Button } from "../../components/Button";
import { Icon } from "../../components/Icon";
import { Dust, DotForm } from "../../fx";
import { LogoMark } from "../../shell/LogoMark";
import { Dots } from "./parts";
import { useFocusOnEnter } from "./useLocalProfile";
import { t } from "../../i18n/t";

export type HelloProps = { copy: FirstRunCopy; onNext: () => void; phone?: boolean; onPair?: () => void };

/** Frame 1a: the headline, the one local-first line, and the Moth mark built by moths as the single moth effect. */
export function Hello({ copy, onNext, phone, onPair }: HelloProps) {
  const { hello } = copy;
  const primary = useFocusOnEnter<HTMLButtonElement>();
  if (phone && onPair) {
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
            <h1 className="fr-h1">{hello.pair_title}</h1>
            <p className="fr-body fr-body-lg">{hello.pair_body}</p>
          </div>
          <div className="fr-actions fr-actions-start">
            <Button ref={primary} variant="primary" className="fr-primary" onClick={onPair}>
              <Icon name="camera" />
              {hello.pair_primary}
            </Button>
            <Button variant="ghost" className="fr-quiet" onClick={onNext}>
              {hello.pair_secondary}
            </Button>
          </div>
        </div>
      </>
    );
  }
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
        </div>
      </div>
      <div className="fr-side fr-side-mark">
        <div className="fr-halo" aria-hidden="true" />
        <div className="fr-mark">
          <DotForm spec gap={6} across={72} label={t("The Moth logo, drawn with moths. Click to animate it.")} />
        </div>
      </div>
    </>
  );
}

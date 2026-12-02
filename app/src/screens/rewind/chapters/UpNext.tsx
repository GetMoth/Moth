import type { CSSProperties } from "react";
import { Button } from "../../../components/Button";
import { useShell } from "../../../shell/context";
import { MothHost, RwCover } from "../parts";
import { Reveal } from "../reveal";
import { staggerAt } from "../revealUtil";
import type { BodyProps } from "../types";
import { t } from "../../../i18n/t";

export function UpNext({ chapter, body }: BodyProps<"up_next">) {
  const { go, closeRewind } = useShell();
  return (
    <div className="rwa rwc-un">
      <div className="rwc-un-lead">
        <Reveal as="span" className="rwa-kick rwc-lavender-text">
          {chapter.kicker}
        </Reveal>
        <Reveal as="h2" delay={0.1} className="rwc-un-title">
          {chapter.headline}
        </Reveal>
        <Reveal delay={0.7} className="rwc-un-cta">
          <Button
            variant="primary"
            icon="moon-stars"
            onClick={() => {
              closeRewind();
              go("tonight");
            }}
          >
            {body.cta}
          </Button>
        </Reveal>
      </div>
      <ol className="rwc-un-list" style={{ "--n": Math.max(1, body.items.length) } as CSSProperties}>
        {body.items.map((x, i) => {
          const base = staggerAt(0.2, i, 0.15);
          return (
            <li key={x.game.appid} className="rwc-un-item" data-nearest={x.nearest}>
              {x.nearest && <MothHost n={12} size={1.5} pad={44} after={base + 0.5} />}
              <Reveal delay={base} className="rwc-un-card">
                <span className="rwc-un-art">
                  <RwCover cover={x.game} className="rwc-un-cover" />
                  <span className="rwc-un-pos">{x.position}</span>
                </span>
                <span className="rwc-un-name">{x.game.name}</span>
                <span className="rwc-un-when">
                  {x.hours_left_label === null && x.est_date_label === null ? (
                    <span>{t("Estimating…")}</span>
                  ) : (
                    <>
                      <span className="rwc-un-left">{x.hours_left_label ?? t("Estimating…")}</span>
                      {x.est_date_label && <span>{x.est_date_label}</span>}
                    </>
                  )}
                </span>
              </Reveal>
            </li>
          );
        })}
      </ol>
    </div>
  );
}

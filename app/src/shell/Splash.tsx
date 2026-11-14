import { useEffect, useState } from "react";
import { SplashMark } from "./fxSlots";
import { useReducedMotion } from "../fx";
import { splashTimings } from "./splashTiming";
import { t } from "../i18n/t";

export function Splash({ onDone }: { onDone: () => void }) {
  const reduced = useReducedMotion();
  const [fading, setFading] = useState(false);

  useEffect(() => {
    const { fadeAt, endAt } = splashTimings(reduced);
    const t1 = setTimeout(() => setFading(true), fadeAt);
    const t2 = setTimeout(onDone, endAt);
    return () => {
      clearTimeout(t1);
      clearTimeout(t2);
    };
  }, [reduced, onDone]);

  return (
    <div role="presentation" className="m-splash" data-fading={fading} onClick={onDone}>
      <div className="m-splash-mark">
        <div className="m-splash-halo" aria-hidden="true" />
        <div className="m-splash-slot">
          <SplashMark />
        </div>
      </div>
      <span className="m-splash-word">moth</span>
      <span className="m-splash-tag">{t("Light in the dark.")}</span>
    </div>
  );
}

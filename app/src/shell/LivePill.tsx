import { Button } from "../components/Button";
import { coverImage, useCoverUrlsVersion } from "../components/coverImage";
import { LiveDot } from "./fxSlots";
import { clockText } from "./liveState";
import { t } from "../i18n/t";

export type LivePillProps = {
  name: string;
  appid?: string;
  seconds: number;
  paused: boolean;
  wide: boolean;
  showPause: boolean;
  progress?: number;
  onOpen: () => void;
  onTogglePause?: () => void;
};

export function LivePill({ name, appid, seconds, paused, wide, showPause, progress, onOpen, onTogglePause }: LivePillProps) {
  useCoverUrlsVersion();
  const label = paused ? t("Resume") : t("Pause");
  return (
    <div className="m-live-pill" data-paused={paused}>
      {progress !== undefined && (
        <span className="m-live-pill-track" aria-hidden="true">
          <span style={{ width: `${Math.min(100, Math.max(0, progress))}%` }} />
        </span>
      )}
      <button type="button" className="m-live-pill-main" aria-label={t("Live session")} onClick={onOpen}>
        <span className="m-live-pill-cover" style={{ backgroundImage: coverImage(name, appid, 240) }} />
        <LiveDot active={!paused} />
        {wide && <span className="m-live-pill-name" title={name}>{name}</span>}
        <span className="m-live-pill-clock">{clockText(seconds)}</span>
      </button>
      {showPause && onTogglePause && (
        <Button variant="ghost" iconOnly icon={paused ? "play" : "pause"} aria-label={label} title={label} onClick={onTogglePause} style={{ width: 30, height: 30, minHeight: 30 }} />
      )}
    </div>
  );
}

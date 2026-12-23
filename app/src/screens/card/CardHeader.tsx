import type { CSSProperties, ReactNode } from "react";
import type { CardHeader as Header } from "../../bindings/CardHeader";
import { BrandLogo } from "../../components/BrandLogo";
import { Button } from "../../components/Button";
import { coverImage, useCoverUrlsVersion } from "../../components/coverImage";
import { Cover } from "../../components/Cover";
import { orderStores } from "../../brand/brands";
import { LiveDot } from "../../shell/fxSlots";
import { clockText, useLiveLoad } from "../../shell/liveState";
import { useNow } from "../../shell/useNow";
import { t } from "../../i18n/t";

export function StatusDot({ status, live = false }: { status: string; live?: boolean }) {
  return <span className="cd-dot" aria-hidden="true" data-status={status} data-live={live} />;
}

export function CopiesWithLogos({ copies }: { copies: NonNullable<Header["copies"]> }) {
  const stores = orderStores(copies.stores);
  return (
    <span className="cd-copies">
      <span className="cd-copies-logos">
        {stores.map((s) => (
          <BrandLogo key={s} id={s} size={16} />
        ))}
      </span>
      {copies.label}
    </span>
  );
}

/** A paired device is recording this game and this device is not: who has it and for how long. Read-only; the controls stay on that device. */
export function ElsewhereLine({ header }: { header: Header }) {
  const load = useLiveLoad();
  const elsewhere = load.kind === "ready" && !header.live && load.status.elsewhere?.appid === header.appid ? load.status.elsewhere : null;
  const now = useNow(!!elsewhere);
  if (!elsewhere) return null;
  const began = Date.parse(elsewhere.start);
  return (
    <p className="cd-elsewhere">
      <LiveDot active />
      <span className="cd-elsewhere-lit">{t("Recording")}</span>{" "}
      <span className="cd-elsewhere-text" dir="auto">{t("on {}", elsewhere.device)}</span>
      <span className="cd-elsewhere-clock" aria-label={t("Session time")}>
        {clockText(Number.isNaN(began) ? 0 : Math.max(0, now - began) / 1000)}
      </span>
    </p>
  );
}

export function CardHeader({ header, status, onClose }: { header: Header; status: ReactNode; onClose: () => void }) {
  useCoverUrlsVersion();
  return (
    <div className="cd-head" style={{ "--cd-art": coverImage(header.name, header.appid) } as CSSProperties}>
      <Cover name={header.name} appid={header.appid} glow={header.glow} live={header.live} liveSwarm="tile" width={92} radius="var(--radius-control)" />
      <div className="cd-head-main">
        <div className="cd-head-top">
          {status}
          <Button variant="ghost" iconOnly icon="x" aria-label={t("Close")} className="cd-close" onClick={onClose} />
        </div>
        <h2 className="cd-name">{header.name}</h2>
        <span className="cd-meta">{header.meta}</span>
        <ElsewhereLine header={header} />
        {header.copies && <CopiesWithLogos copies={header.copies} />}
        {header.shared_line && (
          <span className="cd-shared">
            {header.shared_tag && <span className="lb-shared">{header.shared_tag}</span>}
            {header.shared_line}
          </span>
        )}
      </div>
    </div>
  );
}

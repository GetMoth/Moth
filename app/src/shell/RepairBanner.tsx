import { useEffect, useState } from "react";
import { useApi } from "../api";
import type { RepairBanner as BannerView } from "../bindings/RepairBanner";
import { Button } from "../components/Button";
import { Dialog } from "../components/Dialog";
import { Icon } from "../components/Icon";
import { usePadAction } from "../pad/usePadAction";
import { usePromptPatch } from "../pad/usePromptPatch";
import { useDisplay } from "./display";
import { dismissal } from "./repairDismissal";
import { useShell } from "./context";
import { t } from "../i18n/t";

const POLL_MS = 60_000;

/** "Sync is paused": shown while a repair is pending. Dismiss hides it until the next launch. On a phone it is one line above the Log strip with More; on the Deck it never takes focus (View sends a report, hold View dismisses). */
export function RepairBanner({ phone = false }: { phone?: boolean }) {
  const api = useApi();
  const { openDialog } = useShell();
  const { tv } = useDisplay();
  const [banner, setBanner] = useState<BannerView | null>(null);
  const [hidden, setHidden] = useState(dismissal.hidden);
  const [more, setMore] = useState(false);

  useEffect(() => {
    let live = true;
    const load = () => api.getRepairBanner().then((b) => live && setBanner(b), () => undefined);
    void load();
    const t = setInterval(() => void load(), POLL_MS);
    return () => {
      live = false;
      clearInterval(t);
    };
  }, [api]);

  const shown = !!banner && !hidden;
  const dismiss = () => {
    dismissal.hidden = true;
    setHidden(true);
    setMore(false);
  };
  const send = () => {
    setMore(false);
    openDialog({ kind: "send-report" });
  };
  usePadAction("pad-view", () => (shown ? (send(), true) : false), { enabled: shown });
  usePadAction("pad-view-hold", () => (shown ? (dismiss(), true) : false), { enabled: shown });

  usePromptPatch("repair-view", "view", banner?.send_cta ?? t("Send a report"), shown);

  if (!banner || hidden) return null;
  if (phone) {
    return (
      <>
        <div className="m-repair m-repair-line" role="status" data-testid="repair-banner" data-variant="phone">
          <Icon name="warning" size={16} />
          <span className="m-repair-short">{banner.title}</span>
          <Button size="sm" variant="ghost" onClick={() => setMore(true)}>
            {banner.more_cta}
          </Button>
        </div>
        {more && (
          <Dialog
            title={banner.title}
            onClose={() => setMore(false)}
            closeLabel={t("Close")}
            className="m-repair-sheet"
            actions={
              <>
                <Button variant="ghost" onClick={dismiss}>
                  {banner.dismiss_cta}
                </Button>
                <Button variant="primary" onClick={send}>
                  {banner.send_cta}
                </Button>
              </>
            }
          >
            <p className="rp-intro" data-testid="repair-more">
              {banner.body}
            </p>
          </Dialog>
        )}
      </>
    );
  }
  return (
    <div className="m-repair" role="status" data-testid="repair-banner" data-variant={tv ? "tv" : "desktop"}>
      <Icon name="warning" size={18} />
      <span className="m-repair-text">
        <strong>{banner.title}</strong>
        <span>{banner.body}</span>
      </span>
      <Button size="sm" variant="primary" tabIndex={tv ? -1 : undefined} onClick={send}>
        {banner.send_cta}
      </Button>
      <Button size="sm" variant="ghost" tabIndex={tv ? -1 : undefined} onClick={dismiss}>
        {banner.dismiss_cta}
      </Button>
    </div>
  );
}

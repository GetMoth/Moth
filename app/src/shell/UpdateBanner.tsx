import { useEffect, useRef, useState } from "react";
import { useApi } from "../api";
import type { ReleaseNotes } from "../bindings/ReleaseNotes";
import { useToast } from "../components/toast-context";
import { messageOf } from "../api/errors";
import { Deferred } from "./Deferred";
import { lazyNamed } from "./lazyLoad";
import { TOAST_UNDO_MS } from "../components/Toast";
import { useRetryUpdate } from "./updateRetry";
import { t } from "../i18n/t";

/**
 * The changelog once after an update, and once after a Windows update the toast that it worked or didn't (10 s, with
 * Update). `ready` holds that toast until the splash and first run are gone. The "newer version is ready" line is the
 * Needs-you item from `useUpdateInbox`. Nothing installs by itself.
 */
const WhatsNewDialog = lazyNamed(() => import("./WhatsNewDialog"), "WhatsNewDialog");

export function UpdateBanner({ ready = true }: { ready?: boolean }) {
  const api = useApi();
  const toast = useToast();
  const retry = useRetryUpdate();
  const [seen, setSeen] = useState<ReleaseNotes | null>(null);
  const asked = useRef(false);

  useEffect(() => {
    if (!ready || asked.current) return;
    asked.current = true;
    api.takeUpdateNotice().then(
      (n) => n && requestAnimationFrame(() => toast(n.text, n.retry ? { action: { label: t("Update"), run: retry }, ms: TOAST_UNDO_MS } : undefined)),
      () => undefined,
    );
  }, [ready, api, toast, retry]);

  useEffect(() => {
    let live = true;
    api.getWhatsNew().then((n) => live && setSeen(n), () => undefined);
    return () => {
      live = false;
    };
  }, [api]);

  const closeSeen = () => {
    setSeen(null);
    api.dismissWhatsNew().catch((e: unknown) => toast(messageOf(e)));
  };
  return seen ? (
    <Deferred>
      <WhatsNewDialog notes={seen} onClose={closeSeen} />
    </Deferred>
  ) : null;
}

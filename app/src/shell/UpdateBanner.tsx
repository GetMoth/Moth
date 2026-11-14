import { useEffect, useState } from "react";
import { useApi } from "../api";
import type { ReleaseNotes } from "../bindings/ReleaseNotes";
import { useToast } from "../components/toast-context";
import { messageOf } from "../api/errors";
import { WhatsNewDialog } from "./WhatsNewDialog";
import { t } from "../i18n/t";

/** The changelog once after an update. The "newer version is ready" line is the Needs-you item from `useUpdateInbox`. Nothing installs by itself. */
export function UpdateBanner() {
  const api = useApi();
  const toast = useToast();
  const [seen, setSeen] = useState<ReleaseNotes | null>(null);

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
  return seen ? <WhatsNewDialog notes={seen} heading={t("What's new")} onClose={closeSeen} /> : null;
}

import { useEffect, useState } from "react";
import { useApi } from "../../api";
import type { LaunchSetupView } from "../../bindings/LaunchSetupView";
import { Button } from "../../components/Button";
import { Icon } from "../../components/Icon";
import { useShell } from "../../shell/context";
import { t } from "../../i18n/t";

/** One line on how Play starts this game (Phase 14b); "Change" only where Moth starts it itself. */
export function HowItStarts({ appid, name }: { appid: string; name: string }) {
  const api = useApi();
  const { revision, openDialog } = useShell();
  const [view, setView] = useState<LaunchSetupView | null>(null);
  useEffect(() => {
    let live = true;
    api.getLaunchSetup(appid).then(
      (v) => live && setView(v),
      () => live && setView(null),
    );
    return () => {
      live = false;
    };
  }, [api, appid, revision]);
  if (!view) return null;
  return (
    <div className="cd-starts">
        <span className="cd-install" role="status">
          <Icon name="rocket-launch" />
          {view.line}
        </span>
        {(view.editable || (view.emu && view.emu.choices.length > 1)) && (
          <Button
            variant="ghost"
            size="sm"
            onClick={() => openDialog({ kind: "how", appid, name })}
          >
            {t("Change")}
          </Button>
        )}
    </div>
  );
}

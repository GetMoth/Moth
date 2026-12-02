import { useLiveLoad } from "./liveState";
import { liveLine } from "../live";
import { t } from "../i18n/t";

export function LiveStatusLine() {
  const load = useLiveLoad();
  return (
    <p role="status" className="m-page-status">
      {load.kind === "loading" && t("Loading game detection…")}
      {load.kind === "ready" && liveLine(load.status)}
      {load.kind === "error" && t("Live status unavailable. {}", load.message)}
    </p>
  );
}

import { Button } from "./Button";
import { t } from "../i18n/t";

export function LoadFailed({ message, onRetry }: { message: string; onRetry: () => void }) {
  return (
    <div className="dg-error" role="alert" data-row="load-failed">
      <span>{message}</span>{" "}
      <Button size="sm" variant="secondary" onClick={onRetry}>
        {t("Retry")}
      </Button>
    </div>
  );
}

import { PageLoading } from "../../components/PageLoading";
import { t } from "../../i18n/t";

export function LibraryFallback({ message, onRetry }: { message: string | null; onRetry: () => void }) {
  return <PageLoading page="library" title={t("Library")} error={message} onRetry={onRetry} />;
}

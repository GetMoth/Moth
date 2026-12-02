import { LoadFailed } from "../../components/LoadFailed";
import { t } from "../../i18n/t";

export function LibraryFallback({ message, onRetry }: { message: string | null; onRetry: () => void }) {
  return (
    <section className="m-page" aria-busy={!message} aria-labelledby="lb-fallback-h">
      <h1 id="lb-fallback-h" className="t-page-h1">
        {t("Library")}
      </h1>
      {message && <LoadFailed message={t("Library couldn't load. {}", message)} onRetry={onRetry} />}
    </section>
  );
}

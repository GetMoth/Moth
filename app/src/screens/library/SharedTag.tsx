import { t } from "../../i18n/t";

/** A Steam game a family member shares with the person: only with a key, whose owned list leaves it out. A text pill with no colour of its own; `chip` sits on the cover's top-start corner. */
export function SharedTag({ chip }: { chip?: boolean }) {
  return (
    <span className={chip ? "lb-shared lb-shared-chip" : "lb-shared"} title={t("Shared with you by family on Steam")}>
      {t("Shared")}
    </span>
  );
}

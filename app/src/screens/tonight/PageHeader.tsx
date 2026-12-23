import type { HeaderView } from "../../bindings/HeaderView";
import { Icon } from "../../components/Icon";
import { hhmm } from "../../shell/clockLabel";
import { useDisplay } from "../../shell/display";
import { useNow } from "../../shell/useNow";
import { t } from "../../i18n/t";

export function OfflineBanner() {
  const { tv } = useDisplay();
  return (
    <div role="status" className="tn-offline tn-wide">
      <Icon name="wifi-slash" size={18} />
      {tv ? (
        <>
          <strong>{t("You're offline.")}</strong> <span>{t("Moth keeps recording and syncs when you're back online. Covers load then too.")}</span>
        </>
      ) : (
        t("You're offline. Moth keeps recording and syncs when you're back online.")
      )}
    </div>
  );
}

export function PageHeader({ header }: { header: HeaderView }) {
  const now = useNow(true, 10_000);
  return (
    <div className="tn-page-head tn-wide">
      <div className="tn-title-row">
        <h1 className="t-page-h1">{header.title}</h1>
        <span className="tn-meta">{`${header.meta} · ${hhmm(now)}`}</span>
      </div>
      {header.streak && (
        <span className="tn-streak">
          <Icon name="fire" size={16} />
          {header.streak.label}
        </span>
      )}
    </div>
  );
}

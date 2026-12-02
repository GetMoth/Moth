import { Icon } from "../components/Icon";
import { nav, type Screen } from "./screens";
import { t } from "../i18n/t";

export function BottomTabs({ screen, onGo }: { screen: Screen; onGo: (s: Screen) => void }) {
  return (
    <nav aria-label={t("Main navigation")} className="m-bottom-tabs">
      {nav().map((n) => (
        <button key={n.id} type="button" aria-current={screen === n.id ? "page" : undefined} onClick={() => onGo(n.id)}>
          <Icon name={n.icon} size={22} />
          <span>{n.label}</span>
        </button>
      ))}
    </nav>
  );
}

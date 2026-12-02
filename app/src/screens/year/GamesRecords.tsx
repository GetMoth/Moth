import type { GamesComebacks } from "../../bindings/GamesComebacks";
import type { GamesRecords } from "../../bindings/GamesRecords";
import { Icon } from "../../components/Icon";
import { usePanel } from "../../components/panelContext";
import { PanelHead } from "../../components/PanelParts";
import { usePanelAbout } from "../../components/usePanelAbout";
import { Art } from "./Art";
import { t, tp } from "../../i18n/t";

export function Records({ records, onOpen }: { records: GamesRecords; onOpen: (appid: string) => void }) {
  const panel = usePanel("g_records", "l");
  const { button: info, about } = usePanelAbout(panel, t("Records"), records.note);
  const first = records.cards[0];
  return (
    <section aria-label={t("Records")} className="yr-section pn" {...panel?.props}>
      <PanelHead panel={panel} title={t("Records")} level={3}>
        {info}
      </PanelHead>
      {first && (
        <p className="pn-summary">
          {tp(records.cards.length, "{} record. {}: {}, {}", "{} records. {}: {}, {}", first.label, first.value, first.sub)}
        </p>
      )}
      <p className="yr-lead pn-more">{records.lead}</p>
      <div className="yr-records pn-more">
        {records.cards.map((c) => (
          <button key={c.key} type="button" className="yr-record" disabled={!c.appid} onClick={() => c.appid && onOpen(c.appid)}>
            <span className="yr-record-label">
              <Icon name={c.icon} />
              {c.label}
            </span>
            <span className="yr-record-value">{c.value}</span>
            <span className="yr-record-sub">{c.sub}</span>
          </button>
        ))}
      </div>
      {about}
    </section>
  );
}

export function Comebacks({ comebacks, onOpen }: { comebacks: GamesComebacks; onOpen: (appid: string) => void }) {
  const panel = usePanel("g_comebacks", "l");
  const first = comebacks.items[0];
  return (
    <section aria-label={t("Games you returned to")} className="yr-section pn" {...panel?.props}>
      <PanelHead panel={panel} title={t("Games you returned to")} level={3} />
      {first && (
        <p className="pn-summary">
          {tp(comebacks.items.length, "{} game you returned to. {}: {}, {}", "{} games you returned to. {}: {}, {}", first.game.name, first.gap_label, first.back_label)}
        </p>
      )}
      <p className="yr-lead pn-more">{comebacks.lead}</p>
      <div className="yr-comebacks pn-more">
        {comebacks.items.map((c) => (
          <div key={c.game.appid} className="yr-comeback">
            <span className="yr-comeback-art">
              <Art appid={c.game.appid} name={c.game.name} onOpen={() => onOpen(c.game.appid)} />
              <span className="yr-comeback-gap">
                <Icon name="arrow-u-up-left" />
                <span>{c.gap_label}</span>
              </span>
            </span>
            <span className="yr-comeback-name">{c.game.name}</span>
            <span className="yr-comeback-back">{c.back_label}</span>
          </div>
        ))}
      </div>
    </section>
  );
}

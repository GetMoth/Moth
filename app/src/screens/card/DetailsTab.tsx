import type { CardAbout } from "../../bindings/CardAbout";
import type { ComputerSection } from "../../bindings/ComputerSection";
import type { CopiesSection } from "../../bindings/CopiesSection";
import type { DetailsTab as Details } from "../../bindings/DetailsTab";
import { brandLabel } from "../../brand/brands";
import { BrandLogo } from "../../components/BrandLogo";
import { Button } from "../../components/Button";
import { Icon } from "../../components/Icon";
import { useToast } from "../../components/toast-context";
import { useSync } from "../../shell/sync";
import { CloudLinks } from "./CloudLinks";
import { CoverBlock } from "./CoverBlock";
import { HowItStarts } from "./HowItStarts";
import { MoreMenu } from "./MoreMenu";
import { PopMenu, type PopItem } from "./PopMenu";
import { SaveBackups } from "./SaveBackups";
import { useHandoffs } from "./useHandoffs";
import type { CardMutations } from "./useCardMutations";
import { t } from "../../i18n/t";

type Common = { appid: string; name: string; mutations: CardMutations };

function Computer({ appid, name, computer, hidden, mutations, onAddCloud }: Common & { computer: ComputerSection; hidden: boolean; onAddCloud: () => void }) {
  const h = useHandoffs(appid);
  const sub = [computer.store && brandLabel(computer.store), computer.launcher && computer.launcher !== computer.store ? t("opens in {}", computer.launcher) : null, computer.size_label].filter(Boolean).join(" · ");
  // Where nothing here can install the game (a phone, a PC without Steam): how to get it, in place of a dead button.
  const hint = !computer.installed && !h.house?.install ? h.house?.install_hint : null;
  return (
    <section className="cd-sec" aria-label={t("On this computer")}>
      <span className="cd-label">{t("On this computer")}</span>
      <div className="cd-line">
        <span className="cd-tile" data-on={computer.installed}>
          <Icon name={computer.installed ? "hard-drives" : "cloud-arrow-down"} />
        </span>
        <span className="cd-line-text">
          <b>{computer.installed ? t("Installed") : t("Not installed")}</b>
          {sub && <span>{sub}</span>}
          {hint && <span>{hint}</span>}
        </span>
      </div>
      {computer.installed && (
        <>
          <HowItStarts appid={appid} name={name} />
          <div className="cd-pair">
            {h.house?.open_folder && (
              <Button variant="secondary" icon="folder-open" onClick={h.openFolder}>
                {t("Open folder")}
              </Button>
            )}
            {h.house?.store && (
              <Button variant="secondary" icon="storefront" onClick={h.showInStore}>
                {t("Store page")}
              </Button>
            )}
            <MoreMenu appid={appid} name={name} hidden={hidden} wishlist={false} scope="computer" mutations={mutations} onAddCloud={onAddCloud} />
          </div>
        </>
      )}
      {!computer.installed && h.house?.install && (
        <div className="cd-pair">
          <Button variant="secondary" icon="download-simple" onClick={h.install}>
            {h.house.install.label}
          </Button>
        </div>
      )}
    </section>
  );
}

function CopyOwnership({ copy, options, mutations }: { copy: CopiesSection["rows"][number]; options: CopiesSection["options"]; mutations: CardMutations }) {
  const items: PopItem[] = options.map((o) => ({ id: o.key, label: o.label, icon: o.icon, selected: o.key === copy.ownership, run: () => o.key !== copy.ownership && mutations.setCopyOwnership(copy.appid, o.key) }));
  return (
    <PopMenu
      label={t("How you own the {} copy", brandLabel(copy.store))}
      items={items}
      align="end"
      width={200}
      trigger={(p) => (
        <button type="button" className="cd-own" aria-label={t("{}, {} copy", copy.ownership_label, brandLabel(copy.store))} {...p}>
          <Icon name={copy.ownership_icon} />
          {copy.ownership_label}
          <Icon name="caret-down" />
        </button>
      )}
    />
  );
}

function Copies({ appid, copies, note, mutations }: { appid: string; copies: CopiesSection; note: Details["ownership_note"]; mutations: CardMutations }) {
  const { rows } = copies;
  const others = rows.filter((r) => r.appid !== appid);
  const split = copies.can_split && others.length > 0;
  return (
    <section className="cd-sec" aria-label={t("Copies")}>
      <div className="cd-sec-head">
        <span className="cd-label">{t("Copies")}</span>
        <span className="cd-count-small">{copies.count_label}</span>
      </div>
      <ul className="cd-copy-list">
        {rows.map((r) => (
          <li key={r.appid} className="cd-copy">
            <BrandLogo id={r.store} tile={36} size={20} tint={16} />
            <span className="cd-line-text">
              <b>{brandLabel(r.store)}</b>
              <span>{r.role_label ? `${r.role_label} · ` : ""}{t("{} played", r.hours_label)}</span>
            </span>
            <CopyOwnership copy={r} options={copies.options} mutations={mutations} />
          </li>
        ))}
      </ul>
      {note && (
        <span className="cd-own-note" data-urgent={note.urgent}>
          {note.text}
        </span>
      )}
      {copies.merged_line && (
        <div className="cd-merge">
          <Icon name="link-simple" />
          <span>{copies.merged_line}</span>
          {split &&
            (others.length === 1 ? (
              <button type="button" className="cd-link" aria-label={t("Split the {} copy off", brandLabel(others[0]!.store))} onClick={() => mutations.splitCopy(others[0]!.appid)}>
                {t("Split")}
              </button>
            ) : (
              <PopMenu
                label={t("Split")}
                items={others.map((r) => ({ id: r.appid, label: t("Copy on {}", brandLabel(r.store)), icon: "link-break", run: () => mutations.splitCopy(r.appid) }))}
                align="end"
                width={220}
                trigger={(p) => (
                  <button type="button" className="cd-link" {...p}>
                    {t("Split")}
                  </button>
                )}
              />
            ))}
        </div>
      )}
      {copies.can_add_copy && (
        <button type="button" className="cd-add" onClick={mutations.addCopy}>
          <Icon name="plus" />
          {t("Add another copy of this game")}
        </button>
      )}
    </section>
  );
}

function About({ about }: { about: CardAbout }) {
  const sync = useSync();
  const toast = useToast();
  const busy = sync.scope !== null;
  const lookUp = () => {
    const off = sync.copy?.sync_all_off;
    if (off) toast(off);
    else sync.start("all");
  };
  return (
    <section className="cd-sec" aria-label={t("About the game")}>
      <div className="cd-sec-head">
        <span className="cd-label">{t("About the game")}</span>
        <span className="cd-count-small">{about.source_label ?? (about.rows.length === 0 ? t("No details yet") : null)}</span>
      </div>
      {about.rows.length > 0 && (
        <dl className="cd-about">
          {about.rows.map((r) => (
            <div key={r.label}>
              <dt>{r.label}</dt>
              <dd>{r.value}</dd>
            </div>
          ))}
        </dl>
      )}
      {about.rows.length === 0 && (
        <div className="cd-line">
          <span className="cd-line-text">
            <span>{about.empty_line ?? t("No details yet.")}</span>
          </span>
          {about.can_look_up && (
            <Button variant="secondary" icon="magnifying-glass" disabled={busy} onClick={lookUp}>
              {t("Look it up")}
            </Button>
          )}
        </div>
      )}
    </section>
  );
}

export function DetailsTab({ appid, name, details, hidden, wishlist, mutations, onAddCloud, cloudSignal }: Common & { details: Details; hidden: boolean; wishlist: boolean; onAddCloud: () => void; cloudSignal: number }) {
  const s = details.sections;
  return (
    <div className="cd-pane">
      {wishlist ? (
        details.wishlist_line && (
          <section className="cd-sec" aria-label={t("On your wishlist")}>
            <div className="cd-line">
              <span className="cd-tile">
                <Icon name="storefront" />
              </span>
              <span className="cd-line-text">
                <b>{details.wishlist_line}</b>
              </span>
            </div>
          </section>
        )
      ) : (
        <>
          <Computer appid={appid} name={name} computer={s.computer} hidden={hidden} mutations={mutations} onAddCloud={onAddCloud} />
          <CloudLinks appid={appid} name={name} openAdd={cloudSignal} />
          <SaveBackups appid={appid} />
        </>
      )}
      {s.copies.rows.length > 0 && <Copies appid={appid} copies={s.copies} note={details.ownership_note} mutations={mutations} />}
      <About about={s.about} />
      <section className="cd-sec" aria-label={t("In Moth")}>
        <span className="cd-label">{t("In Moth")}</span>
        <CoverBlock appid={s.in_moth.cover_appid} name={name} />
        {details.kind && (
          <div className="cd-line">
            <span className="cd-tile">
              <Icon name="sliders-horizontal" />
            </span>
            <span className="cd-line-text">
              <b>{t("Counted as")}</b>
              <span>{details.kind.label}</span>
            </span>
          </div>
        )}
      </section>
    </div>
  );
}

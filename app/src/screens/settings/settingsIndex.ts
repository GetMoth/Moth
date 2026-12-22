import type { SettingsView } from "../../bindings/SettingsView";
import type { DetailTarget } from "./detailContext";
import { t } from "../../i18n/t";

export type SettingsEntry = {
  id: string;
  label: string;
  sub?: string;
  groupId: string;
  groupTitle: string;
  sectionId: string;
  icon: string;
  detail?: DetailTarget;
  searchText: string;
};

function groupFor(view: SettingsView, section: string): { id: string; title: string; icon: string } | null {
  const g = view.nav.find((n) => n.sections.includes(section));
  return g ? { id: g.id, title: g.title, icon: g.icon } : null;
}

/** Builds a flat searchable list of Settings groups, option rows, stores, and sub-pages. */
export function buildSettingsIndex(view: SettingsView): SettingsEntry[] {
  const out: SettingsEntry[] = [];
  const push = (entry: Omit<SettingsEntry, "searchText">, extra: ReadonlyArray<string | null | undefined> = []) => {
    const searchText = [entry.label, entry.sub, entry.groupTitle, ...extra].filter(Boolean).join(" ").toLowerCase();
    out.push({ ...entry, searchText });
  };

  for (const g of view.nav) {
    push({
      id: `group:${g.id}`,
      label: g.title,
      groupId: g.id,
      groupTitle: g.title,
      sectionId: g.sections[0] ?? g.id,
      icon: g.icon,
    });
  }

  for (const og of view.groups) {
    const nav = groupFor(view, og.id);
    if (!nav) continue;
    for (const row of og.rows) {
      push(
        {
          id: `opt:${og.id}:${row.key}`,
          label: row.label,
          sub: row.sub ?? undefined,
          groupId: nav.id,
          groupTitle: nav.title,
          sectionId: og.id,
          icon: nav.icon,
        },
        [og.title, ...row.options.map((o) => o.label)],
      );
      if (row.key === "theme") {
        const label = t("Have a theme key?");
        push(
          {
            id: "detail:theme-key",
            label,
            groupId: nav.id,
            groupTitle: nav.title,
            sectionId: og.id,
            icon: nav.icon,
            detail: { id: "theme-key", title: label },
          },
          [og.title],
        );
      }
    }
  }

  const profileNav = groupFor(view, "profile");
  if (profileNav) {
    push(
      {
        id: "detail:profile",
        label: view.profile.head.title,
        sub: view.profile.head.description,
        groupId: profileNav.id,
        groupTitle: profileNav.title,
        sectionId: "profile",
        icon: profileNav.icon,
        detail: { id: "profile", title: view.profile.head.title },
      },
      [view.profile.name.label, view.profile.handle_field.label, t("Profile picture")],
    );
  }

  const storesNav = groupFor(view, "stores");
  if (storesNav) {
    for (const store of view.stores.rows) {
      push(
        {
          id: `store:${store.id}`,
          label: store.name,
          sub: store.sub,
          groupId: storesNav.id,
          groupTitle: storesNav.title,
          sectionId: "stores",
          icon: storesNav.icon,
          detail: { id: `store:${store.id}`, title: store.name },
        },
        [view.stores.head.title, view.stores.head.description, store.account],
      );
    }
    if (!view.phone) {
      const launchersLabel = t("Launchers on this computer");
      push({
        id: "detail:launchers",
        label: launchersLabel,
        groupId: storesNav.id,
        groupTitle: storesNav.title,
        sectionId: "stores",
        icon: "folder-simple",
        detail: { id: "launchers", title: launchersLabel },
      });
    }
  }

  const pricesNav = groupFor(view, "prices");
  if (pricesNav) {
    const pricesLabel = t("Prices");
    push(
      {
        id: "detail:prices",
        label: pricesLabel,
        sub: t("CheapShark and IsThereAnyDeal"),
        groupId: pricesNav.id,
        groupTitle: pricesNav.title,
        sectionId: "prices",
        icon: pricesNav.icon,
        detail: { id: "prices", title: pricesLabel },
      },
      ["CheapShark", "IsThereAnyDeal"],
    );
  }

  const coversNav = groupFor(view, "covers");
  if (coversNav) {
    const coversTitle = t("Covers and lengths");
    push(
      {
        id: "detail:sgdb",
        label: "SteamGridDB",
        sub: t("Art for games your stores and Lutris have no cover for."),
        groupId: coversNav.id,
        groupTitle: coversNav.title,
        sectionId: "covers",
        icon: coversNav.icon,
        detail: { id: "sgdb", title: "SteamGridDB" },
      },
      [coversTitle, t("Covers")],
    );
    push(
      {
        id: "detail:igdb",
        label: "IGDB",
        sub: t("Lengths for games HowLongToBeat doesn't know."),
        groupId: coversNav.id,
        groupTitle: coversNav.title,
        sectionId: "covers",
        icon: coversNav.icon,
        detail: { id: "igdb", title: "IGDB" },
      },
      [coversTitle],
    );
  }

  const sourcesNav = groupFor(view, "game_sources");
  if (sourcesNav && !view.phone) {
    const items: Array<[string, string]> = [
      ["installed", t("Installed games and game folders")],
      ["emulated", t("Emulated games")],
      ["proton", t("Windows games (Proton)")],
      ["phone-apps", t("Phone apps")],
      ["backups", t("Save backups")],
    ];
    for (const [id, label] of items) {
      push({
        id: `detail:${id}`,
        label,
        groupId: sourcesNav.id,
        groupTitle: sourcesNav.title,
        sectionId: id === "backups" ? "backups" : "game_sources",
        icon: sourcesNav.icon,
        detail: { id, title: label },
      });
    }
  }

  const devicesNav = groupFor(view, "devices");
  if (devicesNav) {
    push(
      {
        id: "section:devices",
        label: view.devices.head.title,
        sub: view.devices.head.description,
        groupId: devicesNav.id,
        groupTitle: devicesNav.title,
        sectionId: "devices",
        icon: "devices",
      },
      [view.devices.pair_label, view.devices.sync_title],
    );
  }

  const dataNav = groupFor(view, "data");
  if (dataNav) {
    const dataDetail: DetailTarget = { id: "data", title: t("Back up, export or import") };
    push(
      {
        id: "detail:data",
        label: t("Back up, export or import"),
        sub: view.data.head.description,
        groupId: dataNav.id,
        groupTitle: dataNav.title,
        sectionId: "data",
        icon: "database",
        detail: dataDetail,
      },
      [view.data.head.title, view.data.import.label, view.data.import.sub, ...view.data.exports.map((e) => e.label), ...view.data.import_choices.map((c) => c.label)],
    );
    push({
      id: "detail:keeps",
      label: view.keeps.head.title,
      sub: view.keeps.head.description,
      groupId: dataNav.id,
      groupTitle: dataNav.title,
      sectionId: "data",
      icon: "shield-check",
      detail: { id: "keeps", title: view.keeps.head.title },
    });
  }

  const shareNav = groupFor(view, "share");
  if (shareNav) {
    push(
      {
        id: "detail:share",
        label: view.share.head.title,
        sub: view.share.head.description,
        groupId: shareNav.id,
        groupTitle: shareNav.title,
        sectionId: "share",
        icon: shareNav.icon,
        detail: { id: "share", title: view.share.head.title },
      },
      view.share.toggles.map((x) => x.label),
    );
  }

  const helpNav = groupFor(view, "help");
  if (helpNav) {
    for (const row of view.help.rows) {
      push(
        {
          id: `help:${row.id}`,
          label: row.label,
          sub: row.sub,
          groupId: helpNav.id,
          groupTitle: helpNav.title,
          sectionId: "help",
          icon: row.icon,
        },
        [view.help.head.title],
      );
    }
  }

  const aboutNav = groupFor(view, "about");
  if (aboutNav) {
    const moreLabel = t("Licences and data sources");
    push(
      {
        id: "detail:about-more",
        label: moreLabel,
        sub: view.about.head.description,
        groupId: aboutNav.id,
        groupTitle: aboutNav.title,
        sectionId: "about",
        icon: aboutNav.icon,
        detail: { id: "about-more", title: moreLabel },
      },
      [view.about.head.title, ...view.about.rows.map((r) => r.label)],
    );
  }

  return out;
}

export function filterSettingsIndex(entries: ReadonlyArray<SettingsEntry>, query: string): SettingsEntry[] {
  const words = query.trim().toLowerCase().split(/\s+/).filter(Boolean);
  if (words.length === 0) return [];
  const matched = entries.filter((e) => words.every((w) => e.searchText.includes(w)));
  const seen = new Set<string>();
  return matched.filter((e) => {
    const key = `${e.groupId}:${e.label.toLowerCase()}`;
    if (seen.has(key)) return false;
    seen.add(key);
    return true;
  });
}

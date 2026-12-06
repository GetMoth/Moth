import type { PhoneGamesView } from "../bindings/PhoneGamesView";
import type { PhoneAddItem } from "../bindings/PhoneAddItem";
import type { PhoneFoundApp } from "../bindings/PhoneFoundApp";
import type { PhoneFoundView } from "../bindings/PhoneFoundView";
import type { MothApi } from "./MothApi";

type Host = Pick<MothApi, "getLibraryView">;

/** `?phonegames=denied` keeps usage access off after Settings; `?phonegames=none` has it on with no games found. */
function phoneScene(): string | null {
  return typeof location === "undefined" ? null : new URLSearchParams(location.search).get("phonegames");
}

export function phoneFixture(host: Host): Pick<MothApi, "getPhoneFound" | "addPhoneGames" | "dismissPhoneApps" | "restorePhoneApps" | "getPhoneGames" | "setPhoneGame" | "removePhoneGame" | "openUsageSettings" | "syncPhoneUsage"> {
  const view: PhoneGamesView = {
    available: true,
    usage_access: false,
    mapped: [],
    suggestions: [{ package: "com.example.hollow", label: "Hollow Knight", appid: "local:hollow", name: "Hollow Knight" }],
    apps: [{ package: "com.example.hollow", label: "Hollow Knight", game: true }, { package: "com.example.maps", label: "Maps", game: false }],
    games: [{ appid: "local:hollow", name: "Hollow Knight" }, { appid: "local:celeste", name: "Celeste" }],
  };
  const found: PhoneFoundApp[] = [
    { package: "com.example.hollow", label: "Hollow Knight", is_game: true, hours_week: 2.4, hours_label: "2.4h", matched: { appid: "local:hollow", name: "Hollow Knight" }, add_note: "Same as Hollow Knight in your library", ticked: true },
    { package: "com.example.new", label: "Brand New", is_game: true, hours_week: 0.7, hours_label: "40m", matched: null, add_note: "Adds as a new game", ticked: true },
    { package: "com.example.maps", label: "Maps", is_game: false, hours_week: null, hours_label: null, matched: null, add_note: "Adds as a new game", ticked: false },
  ];
  const scene = phoneScene();
  if (scene === "none") {
    view.usage_access = true;
    found.splice(0, found.length);
  }
  let dismissed: string[] = [];
  const foundView = (): PhoneFoundView => {
    const open = found.filter((a) => !dismissed.includes(a.package));
    const count = open.filter((a) => a.is_game).length;
    return {
      available: true,
      usage_access: view.usage_access,
      count,
      count_label: `Found on this phone \u00b7 ${count}`,
      apps: structuredClone(open),
      dismissed: found.filter((a) => dismissed.includes(a.package)).map((a) => ({ package: a.package, label: a.label, game: a.is_game })),
    };
  };
  const take = (items: PhoneAddItem[]) => {
    const gone = items.map((i) => i.package);
    for (let i = found.length - 1; i >= 0; i--) if (gone.includes(found[i]?.package ?? "")) found.splice(i, 1);
  };
  const copy = () => Promise.resolve(structuredClone(view));
  return {
    getPhoneFound: () => Promise.resolve(foundView()),
    addPhoneGames: async (items) => {
      const created = items.filter((i) => i.choice.kind === "new_game").length;
      take(items);
      const n = items.length;
      return { joined: n - created, created, failed: [], toast: `Added ${n} ${n === 1 ? "game" : "games"}`, found: foundView(), library: await host.getLibraryView() };
    },
    dismissPhoneApps: (packages) => {
      dismissed = [...new Set([...dismissed, ...packages])];
      return Promise.resolve(foundView());
    },
    restorePhoneApps: (packages) => {
      dismissed = dismissed.filter((p) => !packages.includes(p));
      return Promise.resolve(foundView());
    },
    getPhoneGames: copy,
    setPhoneGame: (packageName, appid) => {
      const app = view.apps.find((a) => a.package === packageName);
      const game = view.games.find((g) => g.appid === appid);
      if (!app || !game) return Promise.reject(new Error("unknown game"));
      view.mapped = [...view.mapped.filter((m) => m.package !== packageName), { package: packageName, label: app.label, appid, name: game.name }];
      view.apps = view.apps.filter((a) => a.package !== packageName);
      view.suggestions = view.suggestions.filter((x) => x.package !== packageName);
      return copy();
    },
    removePhoneGame: (packageName) => {
      const gone = view.mapped.find((m) => m.package === packageName);
      view.mapped = view.mapped.filter((m) => m.package !== packageName);
      if (gone) view.apps = [...view.apps, { package: gone.package, label: gone.label, game: false }];
      return copy();
    },
    openUsageSettings: () => {
      view.usage_access = scene !== "denied";
      return Promise.resolve();
    },
    syncPhoneUsage: () => Promise.resolve(0),
  };
}

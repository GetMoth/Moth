import type { ConnectorLine } from "../bindings/ConnectorLine";
import type { LaunchSetupChange } from "../bindings/LaunchSetupChange";
import type { LaunchSetupView } from "../bindings/LaunchSetupView";
import type { LaunchersView } from "../bindings/LaunchersView";
import type { UmuHelp } from "../bindings/UmuHelp";
import type { EmulationView } from "../bindings/EmulationView";
import type { CloudView } from "../bindings/CloudView";
import type { RemotePlayQuestion } from "../bindings/RemotePlayQuestion";
import type { ConnectCopy } from "../bindings/ConnectCopy";
import type { ExperimentalView } from "../bindings/ExperimentalView";
import type { Service } from "../bindings/Service";
import type { SaveBackupCard } from "../bindings/SaveBackupCard";
import type { SaveBackupSettings } from "../bindings/SaveBackupSettings";
import type { MothApi } from "./MothApi";

/** "How it starts" in the dev fixture: hand-added games (`local:`) are Moth's to start, the rest open in their launcher. */
export function launchSetupFixture(): Pick<
  MothApi,
  | "getLaunchSetup"
  | "setLaunchProgram"
  | "resetLaunchProgram"
  | "pickLaunchProgram"
> {
  const chosen = new Map<string, { program: string; args: string }>();
  const view = (appid: string): LaunchSetupView => {
    if (appid.startsWith("emu:"))
      return {
        line: "Starts in DuckStation.",
        editable: false,
        programs: [],
        program: null,
        args: "",
        note: null,
        advanced: null,
        emu: { choices: [{ id: "duckstation", label: "DuckStation" }, { id: "retroarch", label: "RetroArch" }], chosen: null, default_label: "Like the other PlayStation games" },
      };
    if (!appid.startsWith("local:"))
      return {
        line: "Opens in Steam.",
        editable: false,
        programs: [],
        program: null,
        args: "",
        note: null,
        advanced: null,
        emu: null,
      };
    const programs = [
      {
        path: `/home/mira/Games/${appid.slice(6)}/game.x86_64`,
        label: "game.x86_64",
        recommended: true,
      },
      {
        path: `/home/mira/Games/${appid.slice(6)}/start.sh`,
        label: "start.sh",
        recommended: false,
      },
    ];
    const c = chosen.get(appid);
    const program = c?.program ?? programs[0]?.path ?? null;
    const file = program?.split("/").pop() ?? "it";
    return {
      line: `Starts ${file} directly.`,
      editable: true,
      programs,
      program,
      args: c?.args ?? "",
      note: null,
      advanced: null,
      emu: null,
    };
  };
  const change = (appid: string, toast: string): LaunchSetupChange => ({
    view: view(appid),
    toast,
    undo: "fixture",
  });
  return {
    getLaunchSetup: (appid) => Promise.resolve(view(appid)),
    setLaunchProgram: (appid, program, args) => {
      chosen.set(appid, { program, args });
      return Promise.resolve(
        change(appid, `Play starts ${program.split("/").pop()} now.`),
      );
    },
    resetLaunchProgram: (appid) => {
      chosen.delete(appid);
      return Promise.resolve(
        change(appid, "Play starts it the way Moth found it."),
      );
    },
    pickLaunchProgram: () => Promise.resolve(null),
  };
}

/** "Launchers on this computer" in the dev fixture: Heroic found as a Flatpak, Lutris not found. */
export function launchersFixture(): Pick<
  MothApi,
  | "getLaunchers"
  | "setLauncherUse"
  | "chooseLauncherFolder"
  | "forgetLauncherFolder"
> {
  const state = {
    heroic: true,
    lutris: true,
    lutrisFolder: null as string | null,
  };
  const view = (): LaunchersView => ({
    title: "Launchers on this computer",
    sub: "Games they installed start through them. Nothing to sign in to.",
    rows: [
      {
        id: "heroic",
        name: "Heroic",
        status: "Found (Flatpak) · 23 games",
        found: true,
        use_label: "Use Heroic's games",
        on: state.heroic,
        choose_label: "Choose its folder…",
        chosen: null,
        forget_label: "Forget this folder",
      },
      {
        id: "lutris",
        name: "Lutris",
        status: state.lutrisFolder ? "Found · 4 games" : "Not found",
        found: state.lutrisFolder !== null,
        use_label: "Use Lutris's games",
        on: state.lutris,
        choose_label: "Choose its folder…",
        chosen: state.lutrisFolder,
        forget_label: "Forget this folder",
      },
    ],
    other: state.lutrisFolder
      ? null
      : {
          title: "Other launchers",
          names: "Lutris",
          sub: "Not found on this computer. If one is installed somewhere else, choose its folder.",
          show: "Show",
          hide: "Hide",
        },
  });
  const change = (toast: string) =>
    Promise.resolve({ view: view(), toast, undo: "fixture" });
  return {
    getLaunchers: () => Promise.resolve(view()),
    setLauncherUse: (id, on) => {
      if (id === "heroic") state.heroic = on;
      else state.lutris = on;
      const name = id === "heroic" ? "Heroic" : "Lutris";
      return change(
        on
          ? `Moth uses ${name}'s games again.`
          : `Moth leaves ${name}'s games alone. Their sessions stay.`,
      );
    },
    chooseLauncherFolder: (id) => {
      if (id === "lutris") state.lutrisFolder = "/mnt/games/lutris";
      return change("Moth reads Lutris from /mnt/games/lutris too.");
    },
    forgetLauncherFolder: () => {
      state.lutrisFolder = null;
      return change("Moth looks for Lutris in the usual places only.");
    },
  };
}

const UMU_HELP: UmuHelp = {
  title: "Windows games need umu-launcher.",
  body: "It runs Windows games through Proton and updates Proton itself.",
  command: "sudo pacman -S umu-launcher",
  link: null,
  link_label: "Get umu-launcher",
  copy_label: "Copy",
  check_label: "Try again",
  timer_note: "Until then, Play records this game with a timer.",
};

/** Windows games on Linux in the dev fixture: umu-launcher found, GameMode not installed. */
export function protonFixture(): Pick<
  MothApi,
  | "getProtonStatus"
  | "getWindowsSupport"
  | "getUmuHelp"
  | "startFresh"
  | "setLaunchAdvanced"
  | "checkLaunchEnv"
  | "openProtonDb"
  | "openUmuPage"
  | "getHousekeeping"
  | "openInstallFolder"
  | "uninstallGame"
  | "removeFromInstalled"
  | "showInStore"
  | "installGame"
> {
  return {
    getHousekeeping: (appid) =>
      Promise.resolve(
        appid.startsWith("local:")
          ? {
              open_folder: { label: "Open install folder", note: null },
              uninstall: {
                label: "Uninstall…",
                note: "Moth didn't install this game, so there's no launcher to hand this to.",
              },
              store: null,
              remove_install: null,
              install: null,
              install_hint: null,
            }
          : {
              open_folder: { label: "Open install folder", note: null },
              uninstall: {
                label: "Uninstall…",
                note: "Steam asks before it removes the game.",
              },
              store: { label: "Show in store", note: null },
              remove_install: null,
              install: null,
              install_hint: null,
            },
      ),
    openInstallFolder: () => Promise.resolve(),
    uninstallGame: (appid) =>
      Promise.resolve(
        appid.startsWith("local:")
          ? "Moth didn't install this game, so there's no launcher to hand this to."
          : "Steam asks before it removes the game.",
      ),
    removeFromInstalled: () => Promise.resolve({ toast: "The game is no longer listed as installed. Moth keeps its play history.", undo: "fixture" }),
    showInStore: () => Promise.resolve(),
    installGame: () => Promise.resolve("Steam asks where to install the game."),
    getProtonStatus: () =>
      Promise.resolve({
        line: "Windows games run through Proton",
        ok: true,
        action: "Show details",
      }),
    getWindowsSupport: () =>
      Promise.resolve({
        title: "Windows games support",
        lines: [
          {
            label: "umu-launcher",
            value: "Found · 1.4.4",
            ok: true,
            fix: null,
          },
          { label: "Vulkan", value: "Available", ok: true, fix: null },
          {
            label: "Disk space for Windows games",
            value: "212.4 GB free",
            ok: true,
            fix: null,
          },
          {
            label: "GameMode",
            value: "Optional, not installed",
            ok: true,
            fix: null,
          },
        ],
        help: null,
      }),
    getUmuHelp: () => Promise.resolve(UMU_HELP),
    startFresh: () =>
      Promise.resolve({
        toast:
          "Moth set this game's Proton files aside and starts it with new ones.",
        undo: "fixture",
      }),
    checkLaunchEnv: () => Promise.resolve(null),
    setLaunchAdvanced: (appid) =>
      Promise.resolve({
        view: {
          line: "Runs through Proton.",
          editable: true,
          programs: [],
          program: `/home/mira/Games/${appid}/Game.exe`,
          args: "",
          note: null,
          advanced: null,
          emu: null,
        },
        toast: "Saved. Play uses it from the next start.",
        undo: "fixture",
      }),
    openProtonDb: () => Promise.resolve(),
    openUmuPage: () => Promise.resolve(),
  };
}

/** Emulated games in the dev fixture: a SNES folder, RetroArch with snes9x found. */
export function emulationFixture(): Pick<
  MothApi,
  | "getEmulation"
  | "addEmuFolder"
  | "removeEmuFolder"
  | "setEmuDefault"
  | "setEmuGameEmulator"
  | "scanEmulated"
> {
  const folders: { path: string; system: string; label: string }[] = [
    { path: "/home/mira/Games/SNES", system: "snes", label: "SNES" },
  ];
  const systems = [
    { id: "snes", label: "SNES" },
    { id: "ps1", label: "PlayStation" },
    { id: "ps2", label: "PlayStation 2" },
    { id: "ps3", label: "PlayStation 3" },
    { id: "gc", label: "GameCube / Wii" },
    { id: "psp", label: "PSP" },
    { id: "gba", label: "Game Boy Advance" },
    { id: "nds", label: "Nintendo DS" },
  ];
  const view = (): EmulationView => ({
    title: "Emulated games",
    sub: "Files started in your emulator count as the game. Add a folder per system.",
    folders: folders.map((f) => ({
      path: f.path,
      system: f.system,
      sub: `${f.label} · 42 games`,
      remove_label: "Remove",
    })),
    empty: "No folders yet.",
    add_label: "Add a folder…",
    system_label: "System",
    systems,
    used: folders.some((f) => f.system === "snes")
      ? [
          {
            id: "snes",
            name: "SNES",
            line: "Starts in RetroArch (snes9x).",
            emulators: [{ id: "retroarch", label: "RetroArch" }],
            chosen: "retroarch",
          },
        ]
      : [],
    scan_label: "Look again",
    rules:
      "Moth only starts files in these folders. It never downloads games, BIOS files or cores.",
  });
  const change = (toast: string | null) =>
    Promise.resolve({ view: view(), toast });
  return {
    getEmulation: () => Promise.resolve(view()),
    addEmuFolder: (system) => {
      const label = systems.find((s) => s.id === system)?.label ?? system;
      folders.push({ path: `/home/mira/Games/${label}`, system, label });
      return change("42 emulated games found in 2 folders.");
    },
    removeEmuFolder: (path) => {
      folders.splice(
        folders.findIndex((f) => f.path === path),
        1,
      );
      return change(
        "Folder removed. Its games and their play stay in your Library.",
      );
    },
    setEmuDefault: () => change("PlayStation games start in RetroArch now."),
    setEmuGameEmulator: () =>
      Promise.resolve("This game starts in RetroArch now."),
    scanEmulated: () => change("42 emulated games found in 1 folder."),
  };
}

/** Cloud links in the dev fixture: none until one is added. */
export function cloudFixture(): Pick<MothApi, "getCloudLinks" | "addCloudLink" | "removeCloudLink" | "onCloudSessionEnded"> {
  const links = new Map<string, Service[]>();
  const names: Record<Service, string> = { xbox_cloud: "Xbox Cloud", geforce_now: "GeForce NOW" };
  const view = (appid: string): CloudView => ({
    title: "Also on",
    links: (links.get(appid) ?? []).map((service) => ({ service, name: names[service], play_label: `Play on ${names[service]}`, remove_label: "Remove" })),
    add_label: "Add a cloud link…",
    add_hint: "Paste the game's link from Xbox Cloud Gaming or GeForce NOW.",
    note: "Cloud play records with a timer: press Stop when you're done.",
  });
  return {
    getCloudLinks: (appid) => Promise.resolve(view(appid)),
    addCloudLink: (appid, link) => {
      const service: Service | null = link.includes("xbox.com/") ? "xbox_cloud" : link.includes("geforcenow.com") ? "geforce_now" : null;
      if (!service) return Promise.reject(new Error("That isn't an Xbox Cloud Gaming or GeForce NOW game link. Open the game on the service's site and copy the address."));
      links.set(appid, [...new Set([...(links.get(appid) ?? []), service])]);
      return Promise.resolve({ view: view(appid), toast: `Linked to ${names[service]}. Its play counts towards this game.` });
    },
    removeCloudLink: (appid, service) => {
      links.set(
        appid,
        (links.get(appid) ?? []).filter((s) => s !== service),
      );
      return Promise.resolve({ view: view(appid), toast: `${names[service]} link removed. Its sessions stay.` });
    },
    onCloudSessionEnded: () => () => {},
  };
}

/** Remote Play in the dev fixture: one stream from last night waits for an answer. */
export function remotePlayFixture(): Pick<MothApi, "getRemotePlayQuestions" | "answerRemotePlay" | "discardRemotePlay" | "getRemotePlayButtons" | "playRemote" | "onRemotePlayEnded"> {
  let questions: RemotePlayQuestion[] = [
    {
      id: 1,
      title: "What did you play on PS5?",
      sub: "1h 12m through PS Remote Play, Thu 15 Oct 20:05–21:17.",
      tag: null,
      recent: [{ appid: "local:elden-ring", name: "Elden Ring" }],
      others: [{ appid: "1145360", name: "Hades" }],
      other_label: "Another game…",
      save_label: "Save",
      later_label: "Ask me later",
      discard_label: "Not a game",
    },
  ];
  const drop = (id: number) => (questions = questions.filter((q) => q.id !== id));
  return {
    getRemotePlayQuestions: () => Promise.resolve(questions),
    answerRemotePlay: (id, appid) => {
      const q = questions.find((x) => x.id === id);
      const name = [...(q?.recent ?? []), ...(q?.others ?? [])].find((g) => g.appid === appid)?.name ?? "it";
      drop(id);
      return Promise.resolve(`Saved 1h 12m of ${name} on PS5.`);
    },
    discardRemotePlay: (id) => {
      drop(id);
      return Promise.resolve("Not recorded.");
    },
    getRemotePlayButtons: (appid) => Promise.resolve(appid === "local:elden-ring" ? [{ streamer: "ps_remote_play", label: "Play on PS5 (PS Remote Play)", tag: null }] : []),
    playRemote: () => Promise.resolve("Starting PS Remote Play. Moth records it on PS5 for Elden Ring until you close it."),
    onRemotePlayEnded: () => () => {},
  };
}

const TAG = "Unofficial · Experimental";

/** The shared connector row's words for the fixture's two experimental stores (the real ones come from `moth_core::connector_state`). */
function lineOf(connected: boolean, off: boolean, sub: string): ConnectorLine {
  if (off) return { state: "turned_off_by_user", icon: "pause", tone: "plain", text: "Turned off", action: null, sync_now: false, why: null, inbox: null };
  if (connected) return { state: "connected", icon: "check-circle", tone: "good", text: sub, action: null, sync_now: false, why: null, inbox: null };
  return { state: "not_connected", icon: null, tone: "plain", text: "Not connected", action: null, sync_now: false, why: null, inbox: null };
}

/** Experimental connectors in the dev fixture: listed always, off until switched on or connected; connecting PlayStation works. */
export function experimentalFixture(): Pick<
  MothApi,
  "getExperimental" | "setExperimental" | "setConnectorOff" | "getConnectCopy" | "openConnectorPage" | "startNintendoLogin" | "connectExperimental" | "syncExperimental" | "disconnectExperimental"
> {
  const s = { on: false, ps: false, off: new Set<string>() };
  const view = (): ExperimentalView => ({
    title: "Experimental connectors",
    switch_label: "Use experimental connectors",
    switch_sub: "PlayStation and Switch play time through unpublished services. They can stop working at any time.",
    on: s.on,
    rows: [
      {
        id: "playstation",
        name: "PlayStation",
        tag: TAG,
        off: s.off.has("playstation"),
        sub: s.off.has("playstation") ? "Turned off" : s.ps ? "42 games · refreshed just now" : "Play time per game for PS4 and PS5, from the PlayStation App's play history.",
        problem: null,
        line: lineOf(s.ps, s.off.has("playstation"), "42 games · Refreshed just now"),
        connected: s.ps && !s.off.has("playstation"),
        actions: s.off.has("playstation")
          ? [{ kind: "turn_on", label: "Resume refreshing" }]
          : s.ps
            ? [
                { kind: "sync", label: "Refresh" },
                { kind: "turn_off", label: "Stop refreshing" },
                { kind: "disconnect", label: "Disconnect" },
              ]
            : [{ kind: "connect", label: "Connect" }],
      },
      {
        id: "nintendo",
        name: "Nintendo Switch",
        tag: TAG,
        off: s.off.has("nintendo"),
        sub: s.off.has("nintendo") ? "Turned off" : "Daily play time per game, from Nintendo's Parental Controls app.",
        problem: null,
        line: lineOf(false, s.off.has("nintendo"), ""),
        connected: false,
        actions: s.off.has("nintendo")
          ? [{ kind: "turn_on", label: "Resume refreshing" }]
          : [{ kind: "connect", label: "Connect" }],
      },
    ],
  });
  const change = (toast: string) => Promise.resolve({ view: view(), toast });
  const copy = (id: string): ConnectCopy => {
    const co = id === "playstation" ? "Sony" : "Nintendo";
    return {
      title: id === "playstation" ? "Connect PlayStation" : "Connect Nintendo Switch",
      tag: TAG,
      warnings: [
        `${co} doesn't offer this. Moth reads the same play history through a service ${co} hasn't published. It can stop working at any time, and Moth will tell you when it does.`,
        `The sign-in token works like your password. Moth keeps it only on this device, in the system keychain (the Keystore on Android; on a computer, a protected file if the keychain is unavailable or refuses), and sends it to ${co} only.`,
        `Using it may not be allowed by ${co}'s terms. Moth can't promise your account won't be affected.`,
      ],
      requirement: id === "nintendo" ? "This works only if your Switch is already set up in Nintendo's Parental Controls app." : null,
      steps: ["Sign in.", "Copy the token.", "Paste it here."],
      open_label: id === "playstation" ? "Open the token page" : "Open the Nintendo sign-in",
      open_url: "",
      field_label: id === "playstation" ? "Sign-in token (npsso)" : "The copied link",
      field_placeholder: "",
      agree_label: "I understand this is unofficial and experimental",
      connect_label: "Connect",
      cancel_label: "Cancel",
    };
  };
  return {
    getExperimental: () => Promise.resolve(view()),
    setExperimental: (on) => {
      s.on = on;
      return change(on ? "Experimental connectors on. They're unofficial: read each one's note before connecting." : "Experimental connectors off. Nothing unofficial refreshes.");
    },
    setConnectorOff: (store, off) => {
      if (off) s.off.add(store);
      else s.off.delete(store);
      return change(off ? `${store} is off on this device.` : `${store} turned on. It refreshes again with the next refresh.`);
    },
    getConnectCopy: (id) => Promise.resolve(copy(id)),
    openConnectorPage: () => Promise.resolve(),
    startNintendoLogin: () => Promise.resolve(),
    connectExperimental: (id, pasted) => {
      if (id === "playstation" && pasted.trim().length !== 64) return Promise.reject(new Error("That isn't a sign-in token: it's 64 letters and digits, from the token page after you sign in."));
      if (id === "playstation") s.ps = true;
      return change("PlayStation connected · 42 games. It's unofficial: if Sony changes something, Moth will say so here.");
    },
    syncExperimental: () => change("PlayStation synced. No new play since last time."),
    disconnectExperimental: () => {
      s.ps = false;
      return change("PlayStation disconnected. Its sign-in token is deleted.");
    },
  };
}

/** Save backups in the dev fixture (G7): Ludusavi found on PATH, the switch off, one backup three hours ago. */
export function saveBackupFixture(): Pick<
  MothApi,
  "getSaveBackup" | "backUpSavesNow" | "openSaveBackupFolder" | "openLudusavi" | "getSaveBackupSettings" | "setSaveBackups" | "chooseLudusavi" | "forgetLudusavi" | "openLudusaviPage"
> {
  const card = (line: string, sub: string | null): SaveBackupCard => ({
    title: "Save backups",
    line,
    sub,
    failed: false,
    back_up_label: "Back up now",
    busy_label: "Backing up…",
    folder_label: "Open backup folder",
    ludusavi_label: "Restore in Ludusavi",
  });
  let on = false;
  const settings = (): SaveBackupSettings => ({
    title: "Save backups",
    sub: "Ludusavi copies a game's saves to its backup folder. Restoring stays in Ludusavi.",
    found: true,
    status: "Uses Ludusavi at /usr/bin/ludusavi.",
    switch_label: "Back up saves after playing",
    switch_sub: "When a game closes, Ludusavi backs it up in the background.",
    on,
    choose_label: "Choose Ludusavi…",
    chosen: null,
    forget_label: "Forget",
    page_label: null,
  });
  return {
    getSaveBackup: () => Promise.resolve(card("Saves backed up 3 h ago", "4.2 MB")),
    backUpSavesNow: () => Promise.resolve({ card: card("Saves backed up just now", "4.2 MB"), toast: "Saves backed up." }),
    openSaveBackupFolder: () => Promise.resolve(),
    openLudusavi: () => Promise.resolve(),
    getSaveBackupSettings: () => Promise.resolve(settings()),
    setSaveBackups: (next) => {
      on = next;
      return Promise.resolve({ view: settings(), toast: `Back up saves after playing turned ${next ? "on" : "off"}.` });
    },
    chooseLudusavi: () => Promise.resolve({ view: settings(), toast: null }),
    forgetLudusavi: () => Promise.resolve({ view: settings(), toast: "Moth looks for Ludusavi by itself again." }),
    openLudusaviPage: () => Promise.resolve(),
  };
}

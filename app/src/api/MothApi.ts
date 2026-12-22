import type { HltbNotice } from "../bindings/HltbNotice";
import type { StarFlow } from "../bindings/StarFlow";
import type { StarNudge } from "../bindings/StarNudge";
import type { PricesSetup } from "../bindings/PricesSetup";
import type { DealsView } from "../bindings/DealsView";
import type { FileDrag } from "../bindings/FileDrag";
import type { LicenceInfo } from "../bindings/LicenceInfo";
import type { PackDownload } from "../bindings/PackDownload";
import type { SaveBackupCard } from "../bindings/SaveBackupCard";
import type { SaveBackupDone } from "../bindings/SaveBackupDone";
import type { SaveBackupSettings } from "../bindings/SaveBackupSettings";
import type { SaveBackupSettingsChange } from "../bindings/SaveBackupSettingsChange";
import type { ThemePackView } from "../bindings/ThemePackView";
import type { CameraScan } from "../bindings/CameraScan";
import type { PairingView } from "../bindings/PairingView";
import type { FolderChange } from "../bindings/FolderChange";
import type { InstalledView } from "../bindings/InstalledView";
import type { LocationKind } from "../bindings/LocationKind";
import type { PickedLocation } from "../bindings/PickedLocation";
import type { ScanSummary } from "../bindings/ScanSummary";
import type { DeleteResult } from "../bindings/DeleteResult";
import type { ExportKind } from "../bindings/ExportKind";
import type { ExportOutcome } from "../bindings/ExportOutcome";
import type { ImportKind } from "../bindings/ImportKind";
import type { ImportOutcome } from "../bindings/ImportOutcome";
import type { ResolveCsvMatchOutcome } from "../bindings/ResolveCsvMatchOutcome";
import type { KeyStoreSetup } from "../bindings/KeyStoreSetup";
import type { ReleaseMovedRow } from "../bindings/ReleaseMovedRow";
import type { SavedFilters } from "../bindings/SavedFilters";
import type { SavedViewsChange } from "../bindings/SavedViewsChange";
import type { SavedViewsView } from "../bindings/SavedViewsView";
import type { ViewMode } from "../bindings/ViewMode";
import type { WatcherNotice } from "../bindings/WatcherNotice";
import type { SteamQrView } from "../bindings/SteamQrView";
import type { SteamLibraryRead } from "../bindings/SteamLibraryRead";
import type { LocalStore } from "../bindings/LocalStore";
import type { StoreLocalRead } from "../bindings/StoreLocalRead";
import type { SteamSetup } from "../bindings/SteamSetup";
import type { StoreConnected } from "../bindings/StoreConnected";
import type { StoreChange } from "../bindings/StoreChange";
import type { FirstRunCopy } from "../bindings/FirstRunCopy";
import type { FirstRunEvenings } from "../bindings/FirstRunEvenings";
import type { FirstRunFinished } from "../bindings/FirstRunFinished";
import type { FirstRunResume } from "../bindings/FirstRunResume";
import type { FirstRunView } from "../bindings/FirstRunView";
import type { PermissionAnswer } from "../bindings/PermissionAnswer";
import type { PermissionView } from "../bindings/PermissionView";
import type { PublicPageView } from "../bindings/PublicPageView";
import type { SettingsChange } from "../bindings/SettingsChange";
import type { SettingsView } from "../bindings/SettingsView";
import type { ComingBackView } from "../bindings/ComingBackView";
import type { PlatformHints } from "../bindings/PlatformHints";
import type { ShellPrefs } from "../bindings/ShellPrefs";
import type { CrashOffer } from "../bindings/CrashOffer";
import type { SentPreview } from "../bindings/SentPreview";
import type { AutoReportsView } from "../bindings/AutoReportsView";
import type { CheckView } from "../bindings/CheckView";
import type { TestingView } from "../bindings/TestingView";
import type { ProblemsView } from "../bindings/ProblemsView";
import type { InstallOutcome } from "../bindings/InstallOutcome";
import type { UpdateNotice } from "../bindings/UpdateNotice";
import type { ReleaseNotes } from "../bindings/ReleaseNotes";
import type { RepairBanner } from "../bindings/RepairBanner";
import type { UpdateView } from "../bindings/UpdateView";
import type { ReportPreview } from "../bindings/ReportPreview";
import type { SendOutcome } from "../bindings/SendOutcome";
import type { LongSession } from "../bindings/LongSession";
import type { DeviceSyncOutcome } from "../bindings/DeviceSyncOutcome";
import type { PhoneGamesView } from "../bindings/PhoneGamesView";
import type { PhoneFoundView } from "../bindings/PhoneFoundView";
import type { PhoneAddItem } from "../bindings/PhoneAddItem";
import type { PhoneAddResult } from "../bindings/PhoneAddResult";
import type { DecisionsView } from "../bindings/DecisionsView";
import type { SyncStatusView } from "../bindings/SyncStatusView";
import type { SyncView } from "../bindings/SyncView";
import type { TwinChoice } from "../bindings/TwinChoice";
import type { DataChanged } from "../bindings/DataChanged";
import type { SyncProgress } from "../bindings/SyncProgress";
import type { SyncSummary } from "../bindings/SyncSummary";
import type { AddGameView } from "../bindings/AddGameView";
import type { HideReason } from "../bindings/HideReason";
import type { SameGameCandidates } from "../bindings/SameGameCandidates";
import type { CoverControls } from "../bindings/CoverControls";
import type { CoverSearchView } from "../bindings/CoverSearchView";
import type { PickerSource } from "../bindings/PickerSource";
import type { AddTo } from "../bindings/AddTo";
import type { BulkAction } from "../bindings/BulkAction";
import type { GameCardView } from "../bindings/GameCardView";
import type { HoursFix } from "../bindings/HoursFix";
import type { LibraryChange } from "../bindings/LibraryChange";
import type { LibraryShelves } from "../bindings/LibraryShelves";
import type { LibraryView } from "../bindings/LibraryView";
import type { LiveStatus } from "../bindings/LiveStatus";
import type { LiveStopped } from "../bindings/LiveStopped";
import type { LogSession } from "../bindings/LogSession";
import type { LogSessionView } from "../bindings/LogSessionView";
import type { PlacementChange } from "../bindings/PlacementChange";
import type { PlacementCheck } from "../bindings/PlacementCheck";
import type { PlacementDayInput } from "../bindings/PlacementDayInput";
import type { PlacementView } from "../bindings/PlacementView";
import type { ArrivalVerdict } from "../bindings/ArrivalVerdict";
import type { ArrivalsView } from "../bindings/ArrivalsView";
import type { FillHoursBatchChange } from "../bindings/FillHoursBatchChange";
import type { FillHoursEntry } from "../bindings/FillHoursEntry";
import type { FillHoursView } from "../bindings/FillHoursView";
import type { ChoiceQuestions } from "../bindings/ChoiceQuestions";
import type { RememberedChoices } from "../bindings/RememberedChoices";
import type { UnmatchedChange } from "../bindings/UnmatchedChange";
import type { UnmatchedGame } from "../bindings/UnmatchedGame";
import type { UnmatchedPicker } from "../bindings/UnmatchedPicker";
import type { UnmatchedView } from "../bindings/UnmatchedView";
import type { PlayResult } from "../bindings/PlayResult";
import type { AskKind } from "../bindings/AskKind";
import type { DisconnectStore } from "../bindings/DisconnectStore";
import type { Service } from "../bindings/Service";
import type { SyncScope } from "../bindings/SyncScope";
import type { LaunchFailure } from "../bindings/LaunchFailure";
import type { LaunchSetupChange } from "../bindings/LaunchSetupChange";
import type { LaunchSetupView } from "../bindings/LaunchSetupView";
import type { LaunchersChange } from "../bindings/LaunchersChange";
import type { LaunchersView } from "../bindings/LaunchersView";
import type { Diagnosis } from "../bindings/Diagnosis";
import type { FreshStart } from "../bindings/FreshStart";
import type { ProtonStatus } from "../bindings/ProtonStatus";
import type { UmuHelp } from "../bindings/UmuHelp";
import type { Housekeeping } from "../bindings/Housekeeping";
import type { InstallRemoved } from "../bindings/InstallRemoved";
import type { EmulationChange } from "../bindings/EmulationChange";
import type { EmulationView } from "../bindings/EmulationView";
import type { CloudChange } from "../bindings/CloudChange";
import type { CloudEnded } from "../bindings/CloudEnded";
import type { CloudView } from "../bindings/CloudView";
import type { RemotePlayButton } from "../bindings/RemotePlayButton";
import type { ConnectCopy } from "../bindings/ConnectCopy";
import type { ExperimentalChange } from "../bindings/ExperimentalChange";
import type { ExperimentalView } from "../bindings/ExperimentalView";
import type { RemotePlayQuestion } from "../bindings/RemotePlayQuestion";
import type { ProgramChoice } from "../bindings/ProgramChoice";
import type { RewindMonth } from "../bindings/RewindMonth";
import type { RewindNudge } from "../bindings/RewindNudge";
import type { RewindRebuilt } from "../bindings/RewindRebuilt";
import type { RewindScope } from "../bindings/RewindScope";
import type { SavedRewind } from "../bindings/SavedRewind";
import type { RewindView } from "../bindings/RewindView";
import type { SaveShareResult } from "../bindings/SaveShareResult";
import type { SessionsPage } from "../bindings/SessionsPage";
import type { Status } from "../bindings/Status";
import type { StoreCheckAction } from "../bindings/StoreCheckAction";
import type { SwapView } from "../bindings/SwapView";
import type { TonightChange } from "../bindings/TonightChange";
import type { PlanView } from "../bindings/PlanView";
import type { TonightView } from "../bindings/TonightView";
import type { ComingUpView } from "../bindings/ComingUpView";
import type { UpcomingRelease } from "../bindings/UpcomingRelease";
import type { YearChange } from "../bindings/YearChange";
import type { YearQuery } from "../bindings/YearQuery";
import type { YearSessionEdit } from "../bindings/YearSessionEdit";
import type { DayLog } from "../bindings/DayLog";
import type { NightsView } from "../bindings/NightsView";
import type { YearView } from "../bindings/YearView";

export type PlayOptions = { launch?: boolean };

/** Why the notification dialog opens: a game's release alert, a night's reminder, or Settings. */
export interface PermissionRequest {
  kind: AskKind;
  appid?: string;
  /** ISO date of the planned night. */
  day?: string;
}

/** A native-menu item that needs a screen: the tray's "This isn't the right game" and "Log missed play". */
export type TrayAction = "swap" | "log";
export type Unsubscribe = () => void;

export interface MothApi {
  readonly platform: string;
  /** Calls `cb` when the tray asks for a dialog. Platforms without a tray never call it. */
  onTrayAction(cb: (action: TrayAction) => void): Unsubscribe;
  /** Calls `cb` when the backend changed the live session (watcher or tray). */
  onLiveChanged(cb: () => void): Unsubscribe;
  getLiveStatus(): Promise<LiveStatus>;
  /** Phase 14: `confirmed` answers the once-only question for a program picked by hand. `launch: false` opens nothing and only records; no screen sends it now. */
  play(appid: string, confirmed?: boolean, options?: PlayOptions): Promise<PlayResult>;
  /** "Use a timer instead" after a start failed. */
  playTimer(appid: string): Promise<PlayResult>;
  /** `launch-failed` events: a game Moth started itself ended within seconds; nothing was recorded. */
  onLaunchFailed(cb: (failure: LaunchFailure) => void): Unsubscribe;
  /** "How it starts" on the game card (Phase 14b). */
  getLaunchSetup(appid: string): Promise<LaunchSetupView>;
  /** The program (inside the game's folder) and arguments Moth starts, for a game no launcher can start. */
  setLaunchProgram(appid: string, program: string, args: string): Promise<LaunchSetupChange>;
  resetLaunchProgram(appid: string): Promise<LaunchSetupChange>;
  /** Rust opens the file dialog in the game's folder; `null` when closed. */
  pickLaunchProgram(appid: string): Promise<ProgramChoice | null>;
  /** "Launchers on this computer" in Settings → Stores (Phase 14a2): Heroic and Lutris, wherever they live. */
  getLaunchers(): Promise<LaunchersView>;
  setLauncherUse(id: string, on: boolean): Promise<LaunchersChange>;
  /** Rust opens the folder dialog and checks the folder holds that launcher's records. */
  chooseLauncherFolder(id: string): Promise<LaunchersChange>;
  forgetLauncherFolder(id: string): Promise<LaunchersChange>;
  /** Windows games on Linux (Phase 14c). "Try another Proton" from the failure card. */
  playWithProton(appid: string, proton: string): Promise<PlayResult>;
  /** The Tracking status line; `null` off Linux, where nothing about Proton shows. */
  getProtonStatus(): Promise<ProtonStatus | null>;
  getWindowsSupport(): Promise<Diagnosis>;
  getUmuHelp(): Promise<UmuHelp>;
  /** Moves the game's Proton files aside (never deleted); undoable. */
  startFresh(appid: string): Promise<FreshStart>;
  /** Advanced in "How it starts": `NAME=value` lines and a Proton path (`null` = umu's default). */
  setLaunchAdvanced(appid: string, env: string, proton: string | null, confirmed?: boolean): Promise<LaunchSetupChange>;
  /** A warning to show before saving lines that make a game load other code, or `null` when they are plain. */
  checkLaunchEnv(env: string): Promise<string | null>;
  openProtonDb(steamId: string): Promise<void>;
  openUmuPage(): Promise<void>;
  /** Store hand-offs on the game card (Phase 14d); each button present only when it can do something. */
  getHousekeeping(appid: string): Promise<Housekeeping>;
  openInstallFolder(appid: string): Promise<void>;
  /** Hands uninstalling to whatever installed the game (Moth never deletes it); answers the sentence to show. */
  uninstallGame(appid: string): Promise<string>;
  /** Takes a game whose folder is gone off the installed list (history stays); answers the sentence to show and its undo token. */
  removeFromInstalled(appid: string): Promise<InstallRemoved>;
  showInStore(appid: string): Promise<void>;
  /** Hands installing an owned game to Steam, Heroic or the itch app (Moth installs nothing); answers the sentence to show. */
  installGame(appid: string): Promise<string>;
  /** Save backups through Ludusavi (G7): the card's lines, or `null` without Ludusavi or for a game it can't help with. */
  getSaveBackup(appid: string): Promise<SaveBackupCard | null>;
  /** Waits for Ludusavi to back the game up; answers the new lines and the toast. */
  backUpSavesNow(appid: string): Promise<SaveBackupDone>;
  openSaveBackupFolder(appid: string): Promise<void>;
  /** Restoring stays in Ludusavi: opens its window. */
  openLudusavi(): Promise<void>;
  /** Settings → Tracking, "Save backups"; `null` on a phone. */
  getSaveBackupSettings(): Promise<SaveBackupSettings | null>;
  setSaveBackups(on: boolean): Promise<SaveBackupSettingsChange>;
  /** Rust opens the file dialog and keeps the program only when it answers as Ludusavi. */
  chooseLudusavi(): Promise<SaveBackupSettingsChange>;
  forgetLudusavi(): Promise<SaveBackupSettingsChange>;
  openLudusaviPage(): Promise<void>;
  /** Emulated games (Phase 14e): game folders per system and the emulator each system starts in. */
  getEmulation(): Promise<EmulationView>;
  /** Rust opens the folder dialog; the folder holds games of `system`. */
  addEmuFolder(system: string): Promise<EmulationChange>;
  removeEmuFolder(path: string): Promise<EmulationChange>;
  setEmuDefault(system: string, emulator: string): Promise<EmulationChange>;
  /** A game's own emulator; `null` follows its system's. Answers the toast. */
  setEmuGameEmulator(appid: string, emulator: string | null): Promise<string>;
  scanEmulated(): Promise<EmulationChange>;
  /** Cloud gaming (Phase 14f): a game's links to Xbox Cloud Gaming and GeForce NOW. */
  getCloudLinks(appid: string): Promise<CloudView>;
  /** The link the person pasted; Rust keeps only the service's game id. */
  addCloudLink(appid: string, link: string): Promise<CloudChange>;
  removeCloudLink(appid: string, service: Service): Promise<CloudChange>;
  /** Opens the service and records with a timer on its device. */
  playCloud(appid: string, service: Service): Promise<PlayResult>;
  /** `cloud-session-ended`: which game a cloud session was credited to. */
  onCloudSessionEnded(cb: (ended: CloudEnded) => void): Unsubscribe;
  /** Remote Play as a device (Phase 15a): streams that ended with no game picked, waiting for an answer. */
  getRemotePlayQuestions(): Promise<RemotePlayQuestion[]>;
  /** Saves the stream on the console's device for `appid`; answers the toast. */
  answerRemotePlay(id: number, appid: string): Promise<string>;
  discardRemotePlay(id: number): Promise<string>;
  getRemotePlayButtons(appid: string): Promise<RemotePlayButton[]>;
  /** Opens the streaming app and remembers the game for the stream it starts; answers the toast. */
  playRemote(appid: string, streamer: string): Promise<string>;
  /** `remote-play-ended`: a stream closed. `questionId` is the question it left, or null when it was saved to a game. */
  onRemotePlayEnded(cb: (questionId: number | null) => void): Unsubscribe;
  /** Experimental connectors (Phase 15b–d, G5, G9): PlayStation, Nintendo, Xbox and the EA app, unofficial, behind one switch. */
  getExperimental(): Promise<ExperimentalView>;
  setExperimental(on: boolean): Promise<ExperimentalChange>;
  setConnectorOff(store: string, off: boolean): Promise<ExperimentalChange>;
  /** The connect dialog's words: the warning first. */
  getConnectCopy(id: string): Promise<ConnectCopy>;
  /** Opens the page a connector's first step names (PlayStation's or EA's token page) in the browser. */
  openConnectorPage(id: string): Promise<void>;
  /** Opens the Nintendo Account sign-in in the browser; its final link is pasted back. */
  startNintendoLogin(): Promise<void>;
  connectExperimental(id: string, pasted: string): Promise<ExperimentalChange>;
  syncExperimental(id: string): Promise<ExperimentalChange>;
  disconnectExperimental(id: string): Promise<ExperimentalChange>;
  livePause(): Promise<LiveStatus>;
  liveResume(): Promise<LiveStatus>;
  /** Stop and save; `undo` picks the session back up (none when nothing was recording). */
  liveStop(): Promise<LiveStopped>;
  /** Remove session: ends the recording and saves nothing; `undo` picks it back up. */
  liveDiscard(): Promise<LiveStopped>;
  liveSwap(appid: string): Promise<LiveStatus>;
  /** Undoes a change by the token its response carried. Refetch the view afterwards. */
  undo(token: string): Promise<void>;
  /** Names the undo tokens Notifications › Recent changes shows, so Moth keeps them valid while they show. */
  keepUndoTokens(tokens: ReadonlyArray<string>): Promise<void>;

  getTonightView(): Promise<TonightView>;
  /** The month-by-month list behind the Release radar's "See all upcoming". */
  getComingUp(): Promise<ComingUpView>;
  /** Wishlist games and DLC not out yet, any store, soonest first and undated last, each DLC with its base game: for the goal picker. */
  getUpcomingReleases(): Promise<UpcomingRelease[]>;
  /** `toIndex` counts among the games Up next shows. */
  queueMove(appid: string, toIndex: number): Promise<TonightChange>;
  queueAdd(appid: string): Promise<TonightChange>;
  queueRemove(appid: string): Promise<TonightChange>;
  setGamesAtOnce(count: number): Promise<TonightChange>;
  /** 0-based plan lane, or null for Auto. */
  setPlanPin(appid: string, lane: number | null): Promise<TonightChange>;
  /** ISO date, or null to clear the finish-by date. */
  setPlanDue(appid: string, due: string | null): Promise<TonightChange>;
  /** Finish by follows a wishlist game's release date; `null` keeps today's date as a plain one. */
  setPlanDueRelease(appid: string, releaseAppid: string | null): Promise<TonightChange>;
  /** Beat each of `appids` before `releaseAppid` (a wishlist game or a DLC, dated or not yet) is out: one change, one undo step, one toast. */
  setGoalBefore(appids: string[], releaseAppid: string): Promise<TonightChange>;
  /** The card showed the moved-release note once; it does not come back. */
  /** Unseen "Release date moved" rows for the Needs-you bell: no actions, not counted as decisions. */
  getReleaseMoved(): Promise<ReleaseMovedRow[]>;
  releaseMovedSeen(appid: string): Promise<void>;
  /** Saved Library views, in the person's order, synced like shelves. */
  getSavedViews(): Promise<SavedViewsView>;
  saveView(name: string, sort: string, mode: ViewMode, filters: SavedFilters): Promise<SavedViewsChange>;
  updateView(id: string, sort: string, mode: ViewMode, filters: SavedFilters): Promise<SavedViewsChange>;
  renameView(id: string, name: string): Promise<SavedViewsChange>;
  deleteView(id: string): Promise<SavedViewsChange>;
  orderViews(ids: string[]): Promise<SavedViewsChange>;
  setGoalHours(hours: number): Promise<TonightChange>;
  /** The plan as it would be at these hours a week and games at once. Nothing is saved; Up next's pace slider asks while it is dragged. */
  previewPlan(hours: number, lanes: number): Promise<PlanView>;
  /** `day` is the planned night's ISO date; null `appid` clears the reminder. */
  setNightReminder(day: string, appid: string | null): Promise<TonightChange>;
  setReleaseAlert(appid: string, on: boolean): Promise<TonightChange>;

  /**
   * Library and game card. Filtering, sorting and searching the Library are
   * the screen's job but only by comparing fields the view carries (filter
   * keys, ranks, search text); every label comes from the backend. Each
   * change answers with the fresh Library, the card it came from (when it
   * came from one) and an undo token.
   */
  getLibraryView(): Promise<LibraryView>;
  /** The Library home on a TV: Playing, Up next, Installed, own shelves, Recently played, Not started. */
  getLibraryShelves(): Promise<LibraryShelves>;
  /** Any copy's id opens the game's one card. */
  getGameCard(appid: string): Promise<GameCardView>;
  /** Loads up to `limit` newest sessions grouped by day for a game card's Sessions tab. */
  getCardSessions(appid: string, limit: number): Promise<SessionsPage>;
  getSwapView(): Promise<SwapView>;
  getLogSessionView(): Promise<LogSessionView>;
  /** Adds a theme key (pack or membership); answers with what to tell the person, or fails with why the key is refused. */
  importLicence(token: string): Promise<string>;
  /** Rust opens the Open dialog and adds the key in the chosen file (read up to 64 KB), as `importLicence` adds a paste; `null` when the dialog was closed. */
  loadLicenceFile(): Promise<string | null>;
  /** Adds the key in the file just dropped on the window. Rust kept the dropped file from the system's drop; the page never names one. `null` when nothing was dropped. */
  importDroppedLicence(): Promise<string | null>;
  /** Files dragged over the window, in page pixels: over (and where), dropped (and where) or gone. Platforms without file drops never call it. */
  onFileDrag(cb: (drag: FileDrag) => void): Unsubscribe;
  listLicences(): Promise<LicenceInfo[]>;
  importThemePack(theme: string, pack: string): Promise<string>;
  themePack(theme: string): Promise<ThemePackView | null>;
  /** After a key is added: fetches the sealed pack of every theme the keys open that is not on this device yet. `message` is null when nothing needed fetching. */
  downloadThemePacks(): Promise<PackDownload>;
  /** An empty query shows the dialog's start state. */
  getAddGameView(query: string): Promise<AddGameView>;
  /** `beforeMoth` finishes the game as one done before Moth began watching; it stays out of the Year numbers. */
  setGameStatus(appid: string, status: Status, beforeMoth?: boolean): Promise<LibraryChange>;
  /** Moves an already finished game between "finished now" and "finished before Moth". */
  setFinishedBeforeMoth(appid: string, on: boolean): Promise<LibraryChange>;
  setUpNext(appid: string, on: boolean): Promise<LibraryChange>;
  moveToFront(appid: string): Promise<LibraryChange>;
  setGameAlert(appid: string, on: boolean): Promise<LibraryChange>;
  /** 0-based plan lane, or null for Auto. */
  setGamePin(appid: string, lane: number | null): Promise<LibraryChange>;
  /** ISO date, or null to clear the finish-by date. */
  setGameDue(appid: string, due: string | null): Promise<LibraryChange>;
  /** How a goal is raced: mode `finish_run` | `new_run`, length `main` | `extras` | `complete`. The date goes through `setGameDue`. */
  setGameGoal(appid: string, mode: string, length: string): Promise<LibraryChange>;
  fixHours(appid: string, fix: HoursFix): Promise<LibraryChange>;
  /** The main-story hours the person typed; they win over HowLongToBeat and IGDB and sync. More than 0. */
  setMainTime(appid: string, hours: number): Promise<LibraryChange>;
  /** The HowLongToBeat length this game's estimate counts: `main` (the default), `extras` or `complete`. Per game, synced; other sources stay main story. */
  setLengthChoice(appid: string, length: string): Promise<LibraryChange>;
  /** `copyAppid`, `store` and `storeMinutes` come from the alert. */
  resolveStoreHours(appid: string, copyAppid: string, store: string, storeMinutes: number, action: StoreCheckAction): Promise<LibraryChange>;
  /** Ownership of one copy (digital, physical, game_pass, ps_plus, borrowed); the card lists the copies. */
  setCopyOwnership(appid: string, copyAppid: string, kind: string): Promise<LibraryChange>;
  /** Hide from library. `not_a_game` also leaves the title out of the statistics; `dont_want` only hides it. */
  hideGame(appid: string, reason: HideReason): Promise<LibraryChange>;
  /** Library → Hidden → Show again, for either reason. */
  showGameAgain(appid: string): Promise<LibraryChange>;
  createShelf(name: string): Promise<LibraryChange>;
  deleteShelf(name: string): Promise<LibraryChange>;
  addToShelf(name: string, appids: string[]): Promise<LibraryChange>;
  removeFromShelf(name: string, appids: string[]): Promise<LibraryChange>;
  /** One undo step for the whole selection. */
  bulkUpdate(appids: string[], action: BulkAction): Promise<LibraryChange>;
  logSession(entry: LogSession): Promise<LibraryChange>;
  /** `appid` is a wishlist hit's id; null adds `name` by hand. */
  addGame(name: string, appid: string | null, to: AddTo): Promise<LibraryChange>;
  /** "Add another copy": at most 8 other games whose name matches; an empty query lists none. */
  getAddCopyCandidates(appid: string, query: string): Promise<SameGameCandidates>;
  /** "Add another copy": records `other` and this game as copies of one game. */
  addCopy(appid: string, other: string): Promise<LibraryChange>;
  /** "Split": takes one copy out of the game's group; `copyAppid` comes from the card's copy list, and it needs two or more copies. */
  splitCopy(appid: string, copyAppid: string): Promise<LibraryChange>;

  /**
   * Store hours Moth didn't see, as questions for the Needs-you inbox: one
   * group per sync, each holding its games. Nothing counts until answered.
   */
  getPendingPlacements(): Promise<PlacementView>;
  /** Whether these days would be accepted, with the running total and the reason when not. */
  checkPlacement(id: string, days: PlacementDayInput[]): Promise<PlacementCheck>;
  /** Puts the question's hours on those days as untracked sessions. */
  placeStoreHours(id: string, days: PlacementDayInput[]): Promise<PlacementChange>;
  /** Counts nothing for this question and stops asking. */
  markNotPlay(id: string): Promise<PlacementChange>;
  /** Moth's suggested days for every pending question, or for one sync's group. */
  placeAllSuggested(group: string | null): Promise<PlacementChange>;

  /** Programs Moth saw running that match no game, worded as Needs-you questions (Add / Ignore). */
  getUnmatched(): Promise<UnmatchedView>;
  /** The Add dialog for one program: games matching the typed words, and the typed name as a new game. */
  getUnmatchedCandidates(id: string, query: string): Promise<UnmatchedPicker>;
  /** Learns that this program is that game and saves the run Moth saw as a session. */
  resolveUnmatched(id: string, game: UnmatchedGame): Promise<UnmatchedChange>;
  /** Stops asking about this program, for good. */
  ignoreUnmatched(id: string): Promise<UnmatchedChange>;
  /** Questions Moth asks instead of picking a side when data conflicts (Needs-you). */
  getChoiceQuestions(): Promise<ChoiceQuestions>;
  /** Answers one: `remember` is the scope the question offered, or null for just this time. Returns the toast. */
  answerChoice(id: string, option: string, remember: string | null): Promise<string>;
  /** Saved answers and the 90-day list of what Moth decided from them (Settings > Data). */
  getRememberedChoices(): Promise<RememberedChoices>;
  /** "Ask me again": forgets one saved answer. */
  forgetChoice(kind: string, scope: string): Promise<RememberedChoices>;
  /** Undoes something Moth decided from a saved answer. */
  undoDecided(id: string): Promise<RememberedChoices>;

  /** Bundles a sync brought in that Moth wants to know about: bought now, or had before. */
  getArrivals(): Promise<ArrivalsView>;
  /** Counts the open batch `id` one way or the other for good; returns the toast. */
  answerArrivals(id: string, verdict: ArrivalVerdict): Promise<string>;

  /** Finished games with no hours at all that Moth wants filled in; one game when `appid` is given. */
  getFillHours(appid?: string): Promise<FillHoursView>;
  /** Writes each entry's hours as the game's hours from before Moth and marks the finish as one from before Moth, as one undo step. Rows that cannot be written come back in `refused`. */
  answerFillHoursBatch(entries: FillHoursEntry[]): Promise<FillHoursBatchChange>;
  /** Stops asking about this game, for good. */
  dismissFillHours(appid: string): Promise<void>;

  /**
   * The Year screen: card, Overview, Sessions and Time in one view. A missing
   * query means this year, this week and the latest chapter.
   */
  getYearView(query?: Partial<YearQuery>): Promise<YearView>;
  /** Tonight's Last 7 nights: one week's log plus this week's palette, without the rest of Year. */
  getNightsView(week?: number): Promise<NightsView>;
  /** Asks another device to write its sync file again (after this device read a damaged one); answers the sentence to show. */
  askSyncResend(device: string): Promise<string>;
  /** One day's sessions (`YYYY-MM-DD`), for the day sheet a Stats dot opens. */
  getDaySessions(date: string): Promise<DayLog>;
  /** Edits one session by id and answers with the view for the same query. */
  editYearSession(edit: YearSessionEdit, query?: Partial<YearQuery>): Promise<YearChange>;

  /**
   * The Rewind for the year so far or one finished month: the chapters that
   * have something to say, in order, plus the share card's data. A month that
   * isn't over is refused.
   */
  getRewindView(scope: RewindScope): Promise<RewindView>;
  /** Finished months with play, newest first. */
  getRewindMonths(): Promise<RewindMonth[]>;
  /** Finished months and years that play, newest first; each is saved on this computer. */
  listSavedRewinds(): Promise<SavedRewind[]>;
  /** Builds a finished Rewind again from current data and replaces the saved copy; undoable. */
  rebuildRewind(scope: RewindScope): Promise<RewindRebuilt>;
  /** Needs-you items for a month that just ended and isn't dismissed. */
  getRewindNudges(): Promise<RewindNudge[]>;
  /** Stops the nudge (its `key`) from showing again. */
  dismissRewindNudge(key: string): Promise<void>;
  /** Calls `cb` when the local date changes while the app runs, so day-based items (nudges) can be re-read. */
  onDayChanged(cb: () => void): Unsubscribe;

  /**
   * Where each game's cover image is: its own or cached copy on this device, else the store's
   * address for a Steam game. A game missing from the map gets the generated placeholder.
   */
  getCoverUrls(): Promise<Record<string, string>>;
  /** Calls `cb` when a background sync pass changed sessions, lists or settings, so the screens refetch (`data-changed`). */
  onDataChanged(cb: (change: DataChanged) => void): Unsubscribe;
  /** Calls `cb` when the backend cached new covers, so `getCoverUrls` has fresher answers. */
  onCoversChanged(cb: () => void): Unsubscribe;
  /** Calls `cb` while a cover fill runs, at most every 1.5 s after a cover was stored (`covers-progress`); only first run's Lighting listens. */
  onCoversProgress(cb: () => void): Unsubscribe;
  /** "Art: N of M games have covers · K use the generated placeholder" (empty with no games). */
  getArtReport(): Promise<string>;
  /** The card's Cover block: where the art comes from now and which actions apply. */
  getCoverControls(appid: string): Promise<CoverControls>;
  /** Rust opens the native image dialog and stores the pick as the custom cover; `null` when it was closed. */
  changeCover(appid: string): Promise<LibraryChange | null>;
  removeCustomCover(appid: string): Promise<LibraryChange>;
  /** Searches lutris.net by the game's name (or an edited query) and downloads up to six thumbnails to choose from. */
  searchCoverOptions(appid: string, query?: string): Promise<CoverSearchView>;
  /** The SteamGridDB tab; only with a saved key. Searching sends the game's name (or an edited query) and the key to steamgriddb.com. */
  searchSgdbCoverOptions(appid: string, query?: string): Promise<CoverSearchView>;
  /** Makes search result `index` of that source's tab the custom cover. */
  chooseCover(appid: string, source: PickerSource, index: number): Promise<LibraryChange>;
  /** Opens the system Save dialog; the backend picks the file, never the page. */
  saveShareImage(png: Blob, suggestedName: string): Promise<SaveShareResult>;
  /** Opens the system share sheet with the PNG; "unsupported" when the platform has none, so the caller saves instead. */
  shareShareImage(png: Blob, fileName: string): Promise<"shared" | "cancelled" | "unsupported">;
  /** Puts a PNG on the system clipboard as an image. */
  copyShareImage(png: Blob): Promise<void>;

  /**
   * Settings, profile, support, public page, onboarding and notification
   * permission (Phase 10). Every label comes from the backend; a Settings row
   * sends its `key` and one of its options' `value`.
   */
  getSettingsView(): Promise<SettingsView>;
  /** Answers with the fresh view, the toast and an undo token. */
  setSetting(key: string, value: string): Promise<SettingsChange>;
  /** The one display name. `firstRun`: typed on first run's Profile step, kept as a seed so a name chosen on another device wins. */
  setDisplayName(name: string, options?: { firstRun?: boolean }): Promise<SettingsChange>;
  /** The handle (3 to 30 letters, numbers, dots and underscores), saved as it is typed in Settings > Profile. */
  setHandle(handle: string): Promise<SettingsChange>;
  /** Opens a web link the settings view names, in the system browser. */
  openLink(url: string): Promise<void>;
  /** "Later" on the update inbox item: it comes back with the next daily check. */
  deferUpdate(): Promise<void>;
  /** The exact request the next anonymous count would send, or null when nothing would be sent (count off or note unseen). */
  getCountRequest(): Promise<string | null>;
  /** The person's answer to the count question (the switch, the note's buttons, finishing first run with the line shown): sets the switch and ends the one-time note together. */
  answerCount(on: boolean): Promise<void>;
  /** Opens the native picture dialog and sets the profile picture; null when it was closed. Rejects with a sentence when the file is refused. */
  chooseAvatar(options?: { firstRun?: boolean }): Promise<SettingsChange | null>;
  /** Back to the initial. */
  clearAvatar(options?: { firstRun?: boolean }): Promise<SettingsChange>;
  /** What the shell reads at startup: display settings and whether onboarding is due. */
  getShellPrefs(): Promise<ShellPrefs>;
  uiCopy(): Promise<Record<string, string>>;
  /** Tells the shell the device's language (navigator.language) so a "Same as this device" choice can resolve. */
  setDeviceLocale(locale: string): Promise<void>;
  /** Steam Deck, game mode and battery, as the machine reports them. Never rejects on a machine that says nothing. */
  getPlatformHints(): Promise<PlatformHints>;
  /** The "Welcome back" question for a game that just stopped recording; null when it was under ten minutes or is gone. */
  getComingBack(appid: string): Promise<ComingBackView | null>;
  /** The folder the first launch copied data from, until dismissed; null when nothing was copied. */
  getDataCopyNotice(): Promise<string | null>;
  /** Why game lengths can't be fetched, while that holds; null once HowLongToBeat works again. */
  getHltbNotice(): Promise<HltbNotice | null>;
  dismissDataCopyNotice(): Promise<void>;
  /** Whether the Plan line asks for a GitHub star, and whether starring is set up at all (the About row). */
  getStarNudge(): Promise<StarNudge>;
  /** Asks GitHub for a code; `openBrowser` opens github.com/login/device here (false on TV, which shows a QR code). Rejects when no GitHub App is set up. */
  starStart(openBrowser: boolean): Promise<StarFlow>;
  /** Where the star flow is now; poll it while waiting. */
  starStatus(): Promise<StarFlow>;
  starCancel(): Promise<void>;
  /** "Not now", or Close after Done: the Plan line is hidden for a week (a star hides it for good). */
  dismissStarNudge(): Promise<void>;
  /** The Needs-you item while Moth is not recording; null when it is. */
  getWatcherNotice(): Promise<WatcherNotice | null>;
  /** Restarts the recorder now; answers with the notice that still applies. */
  restartWatcher(): Promise<WatcherNotice | null>;
  /** Opens the one support address; the backend refuses while none is set. */
  openSupportLink(): Promise<void>;
  /** A frontend error for the local problems log; never throws, nothing leaves the device. */
  recordProblem(message: string, detail?: string): Promise<void>;
  /** The crash offer for this launch, or null. Its dialog is the Send a report dialog with `problem: "crash"`. */
  getCrashOffer(): Promise<CrashOffer | null>;
  answerCrashOffer(never: boolean): Promise<void>;
  openFeatureRequest(): Promise<void>;
  /** The "Sync paused" banner, or null while nothing needs repair. */
  getRepairBanner(): Promise<RepairBanner | null>;
  getUpdateView(): Promise<UpdateView>;
  checkForUpdate(): Promise<UpdateView>;
  installUpdate(): Promise<InstallOutcome>;
  /** The changelog to show once after an update; null on a first launch or when already seen. */
  getWhatsNew(): Promise<ReleaseNotes | null>;
  dismissWhatsNew(): Promise<void>;
  /** Once after a Windows update: "Moth updated to …", or the failed install with an Update action. */
  takeUpdateNotice(): Promise<UpdateNotice | null>;
  /** Calls `cb` with the sentence when the Windows installer stopped with an error while Moth was open (`update-failed`). */
  onUpdateFailed(cb: (message: string) => void): Unsubscribe;
  /** Settings → Help: what Moth noticed in the last 30 days, in the error catalog's words. */
  getProblemsView(): Promise<ProblemsView>;
  /** The Send a report dialog: the real report in four sections. `problem` is a problems-list row id, or "crash". */
  buildReportPreview(note?: string, problem?: string): Promise<ReportPreview>;
  /** Native Save dialog for the same report as text; the toast, or null when cancelled. */
  saveReportToFile(note?: string, problem?: string): Promise<string | null>;
  sendReport(note?: string, problem?: string): Promise<SendOutcome>;
  /** Opens a pre-filled GitHub issue holding only the scrubbed one-line summary. */
  openReportIssue(problem?: string): Promise<void>;
  /** The automatic-reports switch's confirmation wording and the list of what was sent. */
  getAutoReportsView(): Promise<AutoReportsView>;
  /** The person read what is sent and agreed; asked once. */
  confirmAutoReports(): Promise<void>;
  clearReportHistory(): Promise<void>;
  /** A sent report from the history, read-only: exactly what went. */
  getSentReportPreview(id: string): Promise<SentPreview>;
  saveSentReportToFile(id: string): Promise<string | null>;
  /** Settings → Help → Testing: the developer switch, the current test label and the wording. */
  getTestingView(): Promise<TestingView>;
  setDeveloperTools(on: boolean): Promise<TestingView>;
  /** Settings → Help → Test this device: the wording and the last result kept on this device. */
  getSelfCheckView(): Promise<CheckView>;
  /** Runs the read-only check; `online` adds the connector calls. */
  runSelfCheck(online: boolean): Promise<CheckView>;
  /** Builds the developer zip (testing tools) and saves or shares it; the sentence to show, or null when cancelled. */
  exportDeveloperBundle(includeTitles: boolean): Promise<string | null>;
  /** Stamped into every log line until cleared; empty clears it. */
  setTestLabel(label: string): Promise<TestingView>;
  /** Writes one `mark` line to the log. */
  markTest(note: string): Promise<void>;
  /** "Was all of that play?": recent recorded sessions far longer than usual, not answered yet. */
  getLongSessions(): Promise<LongSession[]>;
  keepLongSession(id: number): Promise<void>;
  /** Tonight's "Suggestions" when the person picks one; 0 hours (All evening) is remembered but never nudges. */
  setTonightBudget(hours: number, label: string): Promise<void>;
  getPublicPageView(): Promise<PublicPageView>;
  /** Step 0 to 3; `importing` while a sync the person started is still reading. */
  replaySetup(): Promise<void>;
  /**
   * First run (v21 section 3, v22 requests 01 and 02). The copy that does not depend on the library:
   * Hello, the dots, the landing toast.
   */
  getFirstRunCopy(): Promise<FirstRunCopy>;
  /** Every screen's words and states, built by Rust: the stores and sources tiles included. */
  getFirstRunView(): Promise<FirstRunView>;
  /** Where the person left off: the FirstRunStep ordinal (hello 0 to starts_tonight 7). */
  getFirstRunStep(): Promise<FirstRunResume>;
  /**
   * Records the screen the person is on. Evenings sends the hours and week start when confirmed;
   * reaching Evenings without them writes the 8h default once.
   */
  setFirstRunStep(step: number, options?: { hoursPerWeek?: number; weekStart?: "monday" | "sunday" }): Promise<FirstRunResume>;
  /** The Evenings screen for a number of hours a week (2 to 80): the worked example and the stepper's limits. Nothing is saved. */
  getFirstRunEvenings(hoursPerWeek: number, weekStart: "monday" | "sunday"): Promise<FirstRunEvenings>;
  /** The desktop Steam library step: what Steam's own files on this computer hold, read when the step opens. */
  getSteamLibrary(): Promise<SteamLibraryRead>;
  /** Reads Steam's files again: "Look again", and the window regaining focus. */
  rescanSteamLibrary(): Promise<SteamLibraryRead>;
  /** The account the person picked among several; the figures and covers follow it. */
  pickSteamAccount(accountId: string): Promise<SteamLibraryRead>;
  /** Opens the folder picker and reads that folder. Rejects when it holds no Steam library; a cancelled picker answers the current read. */
  chooseSteamFolder(): Promise<SteamLibraryRead>;
  /** Takes the chosen account's library in as the Steam source, without a key. */
  acceptSteamLibrary(): Promise<SteamLibraryRead>;
  /** Adds nothing from Steam and forgets the account choice. */
  skipSteamLibrary(): Promise<void>;
  /** Starts the Steam client ("Open Steam" while no one is signed in). */
  openSteamClient(): Promise<void>;
  /** What GOG Galaxy, Heroic or the installed games on this computer hold for GOG or Epic, read again on each call. Read only. */
  getStoreLocalRead(store: LocalStore): Promise<StoreLocalRead>;
  /** Steam: opens Moth's own sign-in window (OpenID). The result arrives as `onStoreConnected`; the page never sees the assertion. */
  steamLoginStart(): Promise<void>;
  /** Closes the Steam window; `onStoreConnected` then reports the cancel. */
  steamLoginCancel(): Promise<void>;
  /** Steam by profile name or id: reads the public profile and links the account. Rejects with Rust's words when it is not a profile. */
  steamConnectProfile(input: string): Promise<StoreConnected>;
  /**
   * Steam by QR code, scanned with the Steam app (Steam's own sign-in): starts a sign-in, dropping any other in flight,
   * and answers the code to scan, drawn by Rust. Poll after `poll_ms`. No challenge address or token reaches the page.
   */
  steamQrStart(): Promise<SteamQrView>;
  /** Asks Steam once whether the code was scanned and approved. `done`: Steam is connected and `message` is the toast. */
  steamQrPoll(): Promise<SteamQrView>;
  /** Drops the sign-in in flight; nothing is sent to Steam. */
  steamQrCancel(): Promise<void>;
  /**
   * Finish: Up next takes the picks, hours and week start are set, setup is done. One undo token
   * returns to first run. `startFirst` starts the first pick the way Tonight's Play does. `null` hours or week start (the
   * phone) keeps what is stored, or the default hours while nobody chose any.
   */
  finishFirstRun(picks: string[], startFirst: boolean, hoursPerWeek: number | null, weekStart: "monday" | "sunday" | null): Promise<FirstRunFinished>;
  /** Skip for now: done with the defaults and no picks. */
  skipFirstRun(): Promise<void>;
  getPermissionView(request: PermissionRequest): Promise<PermissionView>;
  /** "Allow": asks the system and records the answer. "Not now" needs no call. */
  answerNotificationPermission(): Promise<PermissionAnswer>;

  /**
   * Your data (Settings) and Steam setup. Rust opens the file dialogs and reads or writes the
   * files itself; the page never supplies a path. `imported: false` / `saved: false` means the
   * dialog was closed.
   */
  /** Bottles is read from its own folder when found there; `pick` asks for a file instead. */
  importFile(kind: ImportKind, pick?: boolean): Promise<ImportOutcome>;
  /** Resolves one ambiguous row from a recent import inline without re-importing the file. */
  resolveCsvImportMatch(token: string, key: string, choice: string, remember?: string | null): Promise<ResolveCsvMatchOutcome>;
  exportFile(kind: ExportKind): Promise<ExportOutcome>;
  /** `confirm` must be exactly "DELETE" (Rust checks again). Writes a safety backup first and answers with where it is. */
  deleteAllData(confirm: string): Promise<DeleteResult>;
  /** Restarts Moth; used after Delete all data so onboarding begins on the empty data. */
  restartApp(): Promise<void>;
  /** Tests the pair with one call to Steam and saves it only if Steam accepts it. */
  setSteamCredentials(apiKey: string, steamId: string): Promise<SteamSetup>;
  /** Whether Steam is connected, with the key masked (`•••• 1234`); the key is never returned. */
  getSteamSetup(): Promise<SteamSetup>;
  /** Whether a SteamGridDB key is saved (optional cover source); the key is never returned. */
  getSgdbKeySaved(): Promise<boolean>;
  /** Saves the SteamGridDB key (one test call to SteamGridDB first; only SteamGridDB refusing the key blocks it) and starts a cover fill that uses it. */
  setSgdbKey(apiKey: string): Promise<boolean>;
  /** Forgets the SteamGridDB key; covers already saved stay. */
  clearSgdbKey(): Promise<boolean>;
  /** Whether a Twitch Client ID and Secret for IGDB are saved (optional game-length source); they are never returned. */
  getIgdbKeySaved(): Promise<boolean>;
  /** Saves the Twitch Client ID and Secret for IGDB (one token call to Twitch first; only Twitch refusing them blocks it). The next sync uses them. */
  setIgdbKey(clientId: string, clientSecret: string): Promise<boolean>;
  /** Forgets the IGDB key; lengths already found stay. */
  clearIgdbKey(): Promise<boolean>;
  /** The Deals panel as stored: released wishlist games you do not own and released DLC for games you own, biggest cut first, every Rust-written word. Never asks the network. */
  getDeals(): Promise<DealsView>;
  /** Checks prices now (a game checked within a day is skipped) and returns the new view. Without a saved key nothing goes to IsThereAnyDeal; CheapShark is asked either way. */
  refreshDeals(): Promise<DealsView>;
  /** Whether an IsThereAnyDeal key is saved (never returned), the country prices are asked for, and the countries offered. */
  getPricesSetup(): Promise<PricesSetup>;
  /** Tests the IsThereAnyDeal key with one call and saves it unless IsThereAnyDeal refuses it; the first price check then starts. */
  setItadKey(key: string): Promise<PricesSetup>;
  /** Forgets the IsThereAnyDeal key and every stored price. */
  clearItadKey(): Promise<PricesSetup>;
  /** Saves the two-letter country prices are asked for (this device only). */
  setPricesCountry(country: string): Promise<PricesSetup>;
  /** The stores prices show for on this device; an empty list shows every store. */
  setPricesShops(shops: string[]): Promise<PricesSetup>;
  /** itch.io or Xbox (OpenXBL): tests the key with one call to the service and saves it only if accepted. The key is never returned. */
  setStoreKey(store: string, key: string): Promise<KeyStoreSetup>;
  /** Whether that key store is connected, with the key masked (`•••• 1234`), the account name and every word of its dialog. */
  getStoreSetup(store: string): Promise<KeyStoreSetup>;
  /** GOG or Epic: the address to sign in at, shown to the person (Rust opens nothing). */
  getStoreLoginUrl(store: string): Promise<{ url: string }>;
  /** Opens the store's sign-in page in the system browser. */
  openStoreLogin(store: string): Promise<void>;
  /** GOG or Epic: finishes the code-paste sign-in. */
  connectStore(store: string, code: string): Promise<void>;
  /** GOG or Epic: opens Moth's sign-in window. The result arrives as `onStoreConnected`; the code never reaches the page. */
  storeLoginStart(store: string): Promise<void>;
  /** Closes the sign-in window; `onStoreConnected` then reports "Sign-in cancelled". */
  storeLoginCancel(): Promise<void>;
  /** The sign-in window finished: connected, failed or cancelled. `message` is Rust's toast or reason. */
  onStoreConnected(cb: (result: StoreConnected) => void): Unsubscribe;
  /** Steam, GOG, Epic, itch.io or Xbox: the login or key goes, the library and sessions stay. Answers with the fresh Settings view and the toast. */
  disconnectStore(store: DisconnectStore): Promise<StoreChange>;
  /**
   * Reads every connected store on a worker thread; Settings and onboarding refetch their view afterwards.
   * Progress arrives through `onSyncProgress`. Resolves with Rust's summary; a sync that was already running
   * resolves with `outcome: "already_running"`.
   */
  syncLibrary(): Promise<SyncSummary>;
  /** The same steps for one store: `steam`, `gog`, `epic`, `itch`, `xbox` or `local`. */
  syncStore(store: SyncScope): Promise<SyncSummary>;
  /** Stops the running sync after the call in flight; what it fetched is kept. False when none was running. */
  cancelSync(): Promise<boolean>;
  /** `sync-progress` events (phase, done of total, Rust's text) while a sync runs. */
  onSyncProgress(cb: (progress: SyncProgress) => void): Unsubscribe;

  /** Settings -> Devices: where this profile syncs with its other devices (a folder, other computers on the network, Google Drive). */
  getPhoneGames(): Promise<PhoneGamesView>;
  setPhoneGame(packageName: string, appid: string): Promise<PhoneGamesView>;
  removePhoneGame(packageName: string): Promise<PhoneGamesView>;
  /** Library row "Found on this phone · N" and its sheet. */
  getPhoneFound(): Promise<PhoneFoundView>;
  /** Adds the ticked apps in one call (`same_game` joins a library game, `new_game` creates one); answers the sheet and the Library. */
  addPhoneGames(items: PhoneAddItem[]): Promise<PhoneAddResult>;
  /** "Not games": takes the apps off the sheet and the count (kept on this device only). */
  dismissPhoneApps(packages: string[]): Promise<PhoneFoundView>;
  restorePhoneApps(packages: string[]): Promise<PhoneFoundView>;
  openUsageSettings(): Promise<void>;
  syncPhoneUsage(): Promise<number>;
  getSyncView(): Promise<SyncView>;
  /** Rust opens the native folder dialog; closing it changes nothing. */
  pickSyncFolder(): Promise<SyncView>;
  clearSyncFolder(): Promise<SyncView>;
  /** Listening applies at the next start; each peer is `host` or `host:port`. Rejects with the reason when an address is not valid. */
  setSyncNetwork(listen: boolean, peers: string[]): Promise<SyncView>;
  /** Opens the browser sign-in and resolves when it finishes. */
  connectDrive(): Promise<SyncView>;
  disconnectDrive(): Promise<SyncView>;
  /** One pass over everything set up; a way that failed is named in `problems` and the others still ran. */
  syncDevicesNow(): Promise<DeviceSyncOutcome>;
  /** The code that gives another device this profile's key. */
  showSyncCode(): Promise<string>;
  enterSyncCode(code: string): Promise<void>;
  /** Generates a fresh sync code for this device, clearing its old-key folder chunks and re-announcing mDNS. */
  rotateSyncCode(): Promise<string>;
  /** Opens the pairing dialog's session ("choose", or "show" to start showing a code at once). Every word is Rust's. */
  pairingOpen(mode: "choose" | "show"): Promise<PairingView | null>;
  /** The open session's view; null when there is none or it has ended (the dialog closes). */
  pairingStatus(): Promise<PairingView | null>;
  /** Join with typed text or the text of a scanned QR; the other device's code is the only secret passed. */
  pairingJoin(text: string): Promise<PairingView | null>;
  /** combine, cancel, new_code, retry, back_to_code, back or done. */
  pairingAct(action: string): Promise<PairingView | null>;
  /** The phone camera; `available` is false off Android. */
  scanPairingCode(): Promise<CameraScan>;
  openCameraSettings(): Promise<void>;
  /** False only on a phone that is not on Wi-Fi; pairing then says so first. */
  pairingOnWifi(): Promise<boolean>;
  openWifiSettings(): Promise<void>;
  /** Pairing through the chosen shared folder (PCs and Decks): the dialog on its choice; rejects when no folder is chosen. */
  folderPairingOpen(): Promise<PairingView | null>;
  /** Shows a code (ten minutes) and puts the offer in the folder. */
  folderPairingShow(): Promise<PairingView | null>;
  /** Joins with the code typed from the other device. */
  folderPairingJoin(code: string): Promise<PairingView | null>;
  /** One look at the folder; poll it while the dialog is open. null when no folder pairing is open. */
  folderPairingStatus(): Promise<PairingView | null>;
  /** Closes the dialog and takes this device's pairing files out of the folder; always null. */
  folderPairingCancel(): Promise<PairingView | null>;
  /** The "Needs your decision" list: one row per moment two or more devices recorded, every word from Rust. */
  getSessionTwins(): Promise<DecisionsView>;
  /** `members` are the event ids of one row. merge keeps the first and removes the rest, keep_both removes nothing, remove deletes `remove` (a pair of different games only) on every device. The choice syncs and the row is not asked again. */
  resolveSessionTwins(members: string[], choice: TwinChoice, remove?: string | null): Promise<void>;
  /** The quiet link behind a long backlog of identical pairs: one pass, only for pairs Moth suggests merging; answers Rust's sentence about what it did. */
  mergeIdenticalTwins(): Promise<string>;
  /** The sync status screen: top line, device map, ways to sync, advanced; every word from Rust. */
  getSyncStatus(): Promise<SyncStatusView>;
  /** `id` "this" renames this device. */
  renameSyncDevice(id: string, name: string): Promise<SyncStatusView>;
  /** Stops syncing with that device and drops it from the list; when `rotate` is true, also replaces this device's sync code. */
  forgetSyncDevice(id: string, rotate?: boolean): Promise<SyncStatusView>;
  syncUseDetectedFolder(): Promise<SyncStatusView>;
  syncNetworkToggle(on: boolean): Promise<SyncStatusView>;

  /** Looks for installed games now (Rust reads the launchers); resolves with Rust's summary. */
  scanInstalled(): Promise<ScanSummary>;
  /** Settings -> Tracking: the installed-games row and the game-folder list, every word from Rust. */
  getGameFolders(): Promise<InstalledView>;
  /** Rust opens the native folder dialog; `toast: null` means it was closed. */
  addGameFolder(): Promise<FolderChange>;
  removeGameFolder(path: string): Promise<FolderChange>;
  /** `installed-changed` events: the list of installed games changed, so views should refetch. */
  onInstalledChanged(cb: () => void): Unsubscribe;
  /** Add game dialog: Rust opens the native dialog and keeps the path; the page gets only the name. `null` when closed. */
  pickGameLocation(kind: LocationKind): Promise<PickedLocation | null>;
  clearGameLocation(): Promise<void>;
  /** Adds a game that is in no store; with `useLocation` it uses the location picked last. One undo. */
  addManualGame(name: string, useLocation: boolean): Promise<LibraryChange>;
}

import type { NowGame } from "../../bindings/NowGame";
import type { NowState } from "../../bindings/NowState";
import type { NowView } from "../../bindings/NowView";
import type { LiveElsewhere } from "../../bindings/LiveElsewhere";
import { Button } from "../../components/Button";
import { CoverArt } from "../../components/CoverArt";
import { MothSwarm } from "../../fx/MothSwarm";
import { LiveDot } from "../../shell/fxSlots";
import { clockText } from "../../shell/liveState";
import { useNow } from "../../shell/useNow";
import { useStops } from "../../pad/useStops";
import { useDisplay } from "../../shell/display";
import { PopMenu } from "../card/PopMenu";
import { TvSwarm } from "../../tv/swarm";
import { t } from "../../i18n/t";
import { useShell } from "../../shell/context";
import { usePhone } from "../../shell/usePhonePlatform";
import { useStoreConnected } from "./useStoreConnected";

const GLOW = (a: number) => `color-mix(in srgb,var(--color-accent) ${a}%,transparent)`;

const FILTER: Record<NowState, string> = { recording: "none", paused: "brightness(.72) saturate(.7)", idle: "brightness(.55) saturate(.5)" };

export type NowActions = {
  onOpen: () => void;
  onPlay: (appid: string) => void;
  onStop: () => void;
  onTogglePause: () => void;
  onSwap: () => void;
  onDiscard: () => void;
  onLog: () => void;
};

function HeroCover({ game, state, onOpen }: { game: Pick<NowGame, "name" | "appid">; state: NowState; onOpen: () => void }) {
  const { skip } = useStops();
  const { tv } = useDisplay();
  const lit = state === "recording";
  const ring = lit ? `0 0 0 1px ${GLOW(55)}` : "0 0 0 1px var(--color-neutral-800)";
  return (
    <div className="tn-hero-cover">
      <div className="tn-hero-art">
        {state !== "idle" && (tv ? <TvSwarm recording={lit} steam /> : <MothSwarm pad={44} n={9} size={1.6} behind over steam />)}
        <button type="button" className="tn-hero-btn" {...skip} aria-label={t("Open {}", game.name)} onClick={onOpen} style={{ filter: FILTER[state], boxShadow: ring }}>
          <CoverArt name={game.name} appid={game.appid} />
        </button>
      </div>
    </div>
  );
}

function Kicker({ now }: { now: NowView }) {
  const live = now.state !== "idle";
  const text = now.state === "recording" ? t("Recording") : now.state === "paused" ? t("Paused") : t("Last played {}", now.last_played_ago ?? "").trim();
  const since = live ? `${t("since {}", now.since ?? "")}${now.source_label ? ` · ${now.source_label}` : ""}` : "";
  return (
    <span className="tn-kicker">
      {live && <LiveDot active={now.state === "recording"} />}
      <span className="tn-kicker-text" data-lit={now.state === "recording"}>
        {text}
      </span>
      {since && <span className="tn-kicker-since">{since}</span>}
    </span>
  );
}

function ElsewhereKicker({ elsewhere }: { elsewhere: LiveElsewhere }) {
  return (
    <span className="tn-kicker">
      <LiveDot active />
      <span className="tn-kicker-text" data-lit="true">
        {t("Recording")}
      </span>
      <span className="tn-kicker-since">
        <span className="tn-kicker-device">{t("on {}", elsewhere.device)}</span>
        <span className="tn-kicker-at"> · {t("since {}", hhmm(elsewhere.start))}</span>
      </span>
    </span>
  );
}

function hhmm(iso: string): string {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return "";
  return `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;
}

function ElsewhereClock({ start }: { start: string }) {
  const now = useNow(true);
  const began = Date.parse(start);
  return (
    <div className="tn-clock t-live-clock" data-lit="true" aria-label={t("Session time")}>
      {clockText(Number.isNaN(began) ? 0 : (now - began) / 1000)}
    </div>
  );
}

export function LiveClock({ state, playedSecs, fetchedAt }: { state: NowState; playedSecs: number; fetchedAt: number }) {
  const recording = state === "recording";
  const now = useNow(recording);
  const secs = playedSecs + (recording ? Math.max(0, now - fetchedAt) / 1000 : 0);
  return (
    <div className="tn-clock t-live-clock" data-lit={recording} aria-label={t("Session time")}>
      {clockText(secs)}
    </div>
  );
}

function Progress({ game, lit }: { game: NowGame; lit: boolean }) {
  const pct = game.endless ? 100 : (game.percent ?? 0);
  return (
    <div className="tn-progress">
      <div className="tn-progress-labels">
        <span>{game.played_label}</span>
        <span className="tn-progress-right">{game.percent_label}</span>
      </div>
      <div className="tn-bar" role="progressbar" aria-label={t("Progress to ending")} aria-valuemin={0} aria-valuemax={100} aria-valuenow={pct}>
        <div className="tn-bar-fill" style={{ width: `${pct}%` }}>
          <span className="tn-bar-sheen" data-on={lit} />
        </div>
      </div>
      <p className="tn-say">
        {game.estimate.parts.map((part, i) =>
          part.mono ? (
            <span key={i} className="tn-num">
              {part.text}
            </span>
          ) : (
            <span key={i}>{part.text}</span>
          ),
        )}
      </p>
    </div>
  );
}

function MoreMenu({ game, actions }: { game: NowGame; actions: NowActions }) {
  return (
    <span className="tn-more">
      <PopMenu
        label={t("More for {}", game.name)}
        align="end"
        width={220}
        items={[
          { id: "swap", label: t("Not this game?"), run: actions.onSwap },
          { id: "discard", label: t("Remove session"), danger: true, run: actions.onDiscard },
        ]}
        trigger={(p) => <Button variant="secondary" iconOnly icon="dots-three" aria-label={t("More")} title={t("More")} {...p} />}
      />
    </span>
  );
}

function Actions({ now, game, actions, compact }: { now: NowView; game: NowGame; actions: NowActions; compact?: boolean }) {
  const { stop } = useStops();
  if (now.state === "idle") {
    return (
      <div className="tn-actions">
        <Button key="start" variant="primary" icon="play" onClick={() => actions.onPlay(game.appid)} {...stop("hero", game.appid, "play", "group")}>
          <span>{t("Start {}", game.name)}</span>
        </Button>
        <Button key="log" variant="secondary" icon="plus" onClick={actions.onLog} {...stop("hero", game.appid, "log")}>
          {t("Log a session")}
        </Button>
      </div>
    );
  }
  const paused = now.state === "paused";
  return (
    <div className="tn-actions">
      <Button key="stop" variant="primary" icon="stop" onClick={actions.onStop} {...stop("hero", game.appid, "stop")}>
        {t("Stop and save")}
      </Button>
      <Button key="pause" variant="secondary" icon={paused ? "play" : "pause"} onClick={actions.onTogglePause} {...stop("hero", game.appid, "pause", "group")}>
        {paused ? t("Resume") : t("Pause")}
      </Button>
      {compact ? (
        <MoreMenu game={game} actions={actions} />
      ) : (
        <>
      <Button key="swap" variant="ghost" onClick={actions.onSwap} {...stop("hero", game.appid, "swap")}>
        {t("Not this game?")}
      </Button>
      <Button key="discard" variant="ghost" onClick={actions.onDiscard} {...stop("hero", game.appid, "discard")}>
        {t("Remove session")}
      </Button>
        </>
      )}
    </div>
  );
}

export function NowCard({ now, fetchedAt, actions, compact }: { now: NowView; fetchedAt: number; actions: NowActions; compact?: boolean }) {
  const game = now.game;
  const shell = useShell();
  const phone = usePhone();
  const connected = useStoreConnected();
  if (!game) {
    const noStore = connected === false;
    return (
      <section aria-label={t("Now")} className="tn-now tn-now-empty">
        <p className="tn-empty">{noStore ? t("Connect a store and your games show here.") : t("No games yet. Add a game from your Library.")}</p>
        {connected !== null && (
          <Button variant="secondary" onClick={() => (noStore ? shell.go("settings", { tab: phone ? "devices" : "stores" }) : shell.go("library"))}>
            {noStore ? (phone ? t("Pair your computer") : t("Connect a store")) : t("Open Library")}
          </Button>
        )}
      </section>
    );
  }
  const live = now.state !== "idle";
  return (
    <section aria-label={t("Now")} className="tn-now" data-compact={compact || undefined} data-state={now.state}>
      <HeroCover game={game} state={now.state} onOpen={actions.onOpen} />
      <div className="tn-now-body">
        <Kicker now={now} />
        <h2 className="t-hero-game tn-hero-title">{game.name}</h2>
        {live && now.played_secs != null && <LiveClock state={now.state} playedSecs={now.played_secs} fetchedAt={fetchedAt} />}
        <Progress game={game} lit={now.state === "recording"} />
        <Actions now={now} game={game} actions={actions} compact={compact} />
      </div>
    </section>
  );
}

export function ElsewhereCard({ elsewhere, game, onOpen, compact }: { elsewhere: LiveElsewhere; game: NowGame | null; onOpen: () => void; compact?: boolean }) {
  const { stop } = useStops();
  const known = game?.appid === elsewhere.appid ? game : null;
  return (
    <section aria-label={t("Now")} className="tn-now" data-compact={compact || undefined} data-state="recording" data-elsewhere="true">
      <HeroCover game={elsewhere} state="recording" onOpen={onOpen} />
      <div className="tn-now-body">
        <ElsewhereKicker elsewhere={elsewhere} />
        <h2 className="t-hero-game tn-hero-title">{elsewhere.name}</h2>
        <ElsewhereClock start={elsewhere.start} />
        {known && <Progress game={known} lit />}
        <div className="tn-actions">
          <Button key="card" variant="secondary" icon="caret-right" onClick={onOpen} {...stop("hero", elsewhere.appid, "card", "group")}>
            {t("Game card")}
          </Button>
        </div>
      </div>
    </section>
  );
}

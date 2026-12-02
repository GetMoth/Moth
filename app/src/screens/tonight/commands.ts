import type { TonightView } from "../../bindings/TonightView";
import type { Command } from "../../shell/context";
import type { useTonightActions } from "./useTonightActions";
import { t } from "../../i18n/t";

type Actions = ReturnType<typeof useTonightActions>;

export function tonightCommands(view: TonightView | null, a: Actions): Command[] {
  if (!view) return [];
  const out: Command[] = [];
  const state = view.now.state;
  if (state !== "idle") {
    out.push({ id: "tonight-pause", label: state === "paused" ? t("Resume session") : t("Pause session"), icon: state === "paused" ? "play" : "pause", run: () => void a.togglePause() });
    out.push({ id: "tonight-stop", label: t("Stop and save session"), icon: "stop", run: () => void a.stop() });
    out.push({ id: "tonight-discard", label: t("Remove session"), sub: t("Ends it and saves nothing"), icon: "trash", run: () => void a.discard() });
  }
  const slot = view.picks.slots[1] ?? view.picks.slots[0];
  for (const p of slot?.picks ?? []) out.push({ id: `tonight-play-${p.appid}`, label: t("Play {}", p.name), sub: p.tag, icon: "play", run: () => void a.play(p.appid) });
  for (const p of slot?.picks ?? []) out.push({ id: `tonight-open-${p.appid}`, label: t("Open {}", p.name), sub: t("Game card"), icon: "arrow-square-out", run: () => a.openGame(p.appid) });
  return out;
}

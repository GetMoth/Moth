import { useEffect, useState } from "react";
import { useApi } from "../../api";
import type { Housekeeping } from "../../bindings/Housekeeping";
import type { RemotePlayButton } from "../../bindings/RemotePlayButton";
import { useToast } from "../../components/toast-context";
import { useShell } from "../../shell/context";
import { messageOf, useUndoable } from "../../shell/useUndoable";

/** What the store and the launcher can do for this game (install, folder, store page, uninstall, Remote Play), as the `···` menus list them. */
export function useHandoffs(appid: string, enabled = true) {
  const api = useApi();
  const toast = useToast();
  const { revision } = useShell();
  const undoable = useUndoable();
  const [house, setHouse] = useState<Housekeeping | null>(null);
  const [remote, setRemote] = useState<RemotePlayButton[]>([]);
  useEffect(() => {
    if (!enabled) return;
    let live = true;
    api.getHousekeeping(appid).then(
      (h) => live && setHouse(h),
      () => live && setHouse(null),
    );
    api.getRemotePlayButtons(appid).then(
      (b) => live && setRemote(b),
      () => live && setRemote([]),
    );
    return () => {
      live = false;
    };
  }, [api, appid, revision, enabled]);
  const fail = (e: unknown) => toast(messageOf(e));
  return {
    house,
    remote,
    openFolder: () => void api.openInstallFolder(appid).catch(fail),
    showInStore: () => void api.showInStore(appid).catch(fail),
    install: () => void api.installGame(appid).then((note) => toast(note), fail),
    uninstall: () => void api.uninstallGame(appid).then((note) => toast(note), fail),
    removeInstall: () => void undoable(() => api.removeFromInstalled(appid)),
    playRemote: (streamer: RemotePlayButton["streamer"]) => void api.playRemote(appid, streamer).then(toast, fail),
  };
}

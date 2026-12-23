import { useEffect, useState } from "react";
import { useApi } from "../../api";
import { refreshCovers } from "../../api/covers";
import type { CoverControls } from "../../bindings/CoverControls";
import { Button } from "../../components/Button";
import { coverImage, useCoverUrlsVersion } from "../../components/coverImage";
import { useShell } from "../../shell/context";
import { useUndoable } from "../../shell/useUndoable";
import { PopMenu, type PopItem } from "./PopMenu";
import { t } from "../../i18n/t";

/** In Moth → Cover: a thumbnail, where the art came from, and Change; searching for art and removing a custom cover sit in `···`. Rust opens the file dialog; this only asks. */
export function CoverBlock({ appid, name }: { appid: string; name: string }) {
  useCoverUrlsVersion();
  const api = useApi();
  const undoable = useUndoable();
  const { revision, openDialog } = useShell();
  const [controls, setControls] = useState<CoverControls | null>(null);

  useEffect(() => {
    let live = true;
    api.getCoverControls(appid).then(
      (c) => live && setControls(c),
      () => undefined,
    );
    return () => {
      live = false;
    };
  }, [api, appid, revision]);

  if (!controls) return null;
  const run = (go: () => ReturnType<typeof api.changeCover>) => void undoable(go).then(() => refreshCovers(api));
  const items: PopItem[] = [{ id: "search", label: controls.search_label, icon: "magnifying-glass", run: () => openDialog({ kind: "art", appid }) }];
  if (controls.remove_label) items.push({ id: "remove", label: controls.remove_label, icon: "trash", danger: true, run: () => run(() => api.removeCustomCover(appid)) });
  return (
    <div className="cd-cover-row" data-block="cover">
      <span className="cd-cover-thumb" role="img" aria-label={t("{} cover", name)} style={{ backgroundImage: coverImage(name, appid) }} />
      <span className="cd-cover-text">
        <b>{controls.title}</b>
        <span>{controls.source_line}</span>
      </span>
      <Button variant="ghost" icon="image" onClick={() => run(() => api.changeCover(appid))}>
        {controls.change_label}
      </Button>
      <PopMenu label={t("Cover")} items={items} align="end" width={240} trigger={(p) => <Button variant="ghost" iconOnly icon="dots-three" aria-label={t("More cover options")} {...p} />} />
    </div>
  );
}

import { useState } from "react";
import { Button } from "../../components/Button";
import { PopMenu, type PopItem } from "./PopMenu";
import { HideFromLibraryDialog } from "./HideFromLibraryDialog";
import type { CardMutations } from "./useCardMutations";
import { useHandoffs } from "./useHandoffs";
import { t } from "../../i18n/t";

type Props = {
  appid: string;
  name: string;
  /** Hidden games offer Show again instead of Hide from library. */
  hidden: boolean;
  /** A wishlist game has nothing to hide, install or link. */
  wishlist: boolean;
  /** The card's `···` carries the folder and the store page too; Details → On this computer has those as buttons. */
  scope: "card" | "computer";
  mutations: CardMutations;
  onAddCloud: () => void;
};

/**
 * The `···` menu (frame 1f): the rare things in one place, and the destructive ones last under a divider in coral. The card's menu and
 * the one in Details → On this computer are the same list; the second leaves out what its row already has as buttons.
 */
export function MoreMenu({ appid, name, hidden, wishlist, scope, mutations, onAddCloud }: Props) {
  const [asking, setAsking] = useState(false);
  const h = useHandoffs(appid, !wishlist);
  const items: PopItem[] = [];
  if (scope === "card" && h.house?.install) items.push({ id: "install", label: h.house.install.label, icon: "download-simple", run: h.install });
  if (scope === "card" && h.house?.store) items.push({ id: "store", label: t("Show in store"), icon: "storefront", run: h.showInStore });
  if (scope === "card" && h.house?.open_folder) items.push({ id: "folder", label: t("Open install folder"), icon: "folder-open", run: h.openFolder });
  if (!wishlist) items.push({ id: "cloud", label: t("Add a cloud link"), icon: "cloud", run: onAddCloud });
  for (const r of h.remote) items.push({ id: `remote-${r.streamer}`, label: r.tag ? `${r.label} · ${r.tag}` : r.label, icon: "television-simple", run: () => h.playRemote(r.streamer) });
  if (scope === "card" && !wishlist && hidden) items.push({ id: "show", label: t("Show again"), icon: "eye", run: mutations.showAgain });
  if (scope === "card" && !wishlist && !hidden) items.push({ id: "hide", label: t("Hide from library"), icon: "eye-slash", danger: true, run: () => setAsking(true) });
  if (h.house?.uninstall) items.push({ id: "uninstall", label: h.house.uninstall.label, icon: "trash", danger: true, run: h.uninstall });
  if (h.house?.remove_install) items.push({ id: "remove-install", label: h.house.remove_install.label, icon: "x-circle", run: h.removeInstall });
  if (items.length === 0) return null;
  return (
    <>
      <PopMenu
        label={t("More")}
        items={items}
        align="end"
        width={260}
        trigger={(p) => <Button variant="secondary" iconOnly icon="dots-three" aria-label={t("More")} title={t("More")} data-slot="more" {...p} />}
      />
      {asking && (
        <HideFromLibraryDialog
          name={name}
          onClose={() => setAsking(false)}
          onChoose={(reason) => {
            setAsking(false);
            mutations.hide(reason);
          }}
        />
      )}
    </>
  );
}

import type { HideReason } from "../../bindings/HideReason";
import { Button } from "../../components/Button";
import { Dialog } from "../../components/Dialog";
import { useLayer } from "../../shell/context";
import { PadGlyph } from "../../pad/glyphs";
import { usePad } from "../../pad/padContext";
import { useDisplay } from "../../shell/display";
import { t } from "../../i18n/t";

type Props = { name: string; onChoose: (reason: HideReason) => void; onClose: () => void };

/** Hide from library asks why, because the two reasons count differently: a soundtrack or a tool leaves the statistics, a game you just don't want to see stays in them. */
export function HideFromLibraryDialog({ name, onChoose, onClose }: Props) {
  useLayer("finish", true, onClose);
  const { tv } = useDisplay();
  const { glyphs } = usePad();
  return (
    <Dialog
      title={tv ? t("Remove {} from your Library?", name) : t("Hide {} from your Library?", name)}
      kicker={tv ? undefined : t("Hide from library")}
      onClose={onClose}
      actions={
        <>
          {tv ? (
            <>
              <Button variant="primary" autoFocus onClick={() => onChoose("dont_want")}>
                <PadGlyph button="a" set={glyphs} size={24} />
                {t("Remove")}
              </Button>
              <Button variant="ghost" onClick={onClose}>
                <PadGlyph button="b" set={glyphs} size={24} />
                {t("Keep it")}
              </Button>
              <Button variant="secondary" onClick={() => onChoose("not_a_game")}>
                {t("Not a game")}
              </Button>
            </>
          ) : (
            <>
              <Button variant="ghost" autoFocus onClick={onClose}>
                {t("Cancel")}
              </Button>
              <Button variant="secondary" onClick={() => onChoose("not_a_game")}>
                {t("Not a game")}
              </Button>
              <Button variant="secondary" onClick={() => onChoose("dont_want")}>
                {t("Don't want to see it")}
              </Button>
            </>
          )}
        </>
      }
    >
      <div className="dg-stack">
        {tv && <span>{t("It leaves every shelf and Moth stops suggesting it. Your store copy isn't touched, and you can undo this. Not a game also leaves your statistics.")}</span>}
        {!tv && <span>{name}</span>}
        {!tv && <span>{t("Nothing is deleted: its hours, sessions and finish stay, and it stays hidden through later syncs.")}</span>}
        {!tv && <span>{t("Not a game is for a soundtrack, a tool or a demo, and it also leaves your statistics. Don't want to see it hides a game your statistics keep counting.")}</span>}
        {!tv && <span>{t("To bring it back, open the Hidden filter in the Library, open the game and choose Show again.")}</span>}
      </div>
    </Dialog>
  );
}

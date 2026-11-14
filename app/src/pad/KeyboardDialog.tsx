import { Dialog } from "../components/Dialog";
import "../styles/tv-keyboard.css";
import { useLayer } from "../shell/context";
import { Keyboard } from "./Keyboard";
import { t } from "../i18n/t";

export type KeyboardDialogProps = {
  title: string;
  /** What the field holds now; the keyboard writes through `onChange`. */
  read: () => string;
  onChange: (next: string) => void;
  onClose: () => void;
  /** Show dots instead of the text (keys and passwords). */
  secret?: boolean;
  placeholder?: string;
};

/** A text field on a pad: the text so far above the on-screen keyboard (frame 1k), in a dialog so B and Menu close it and focus returns to the field. */
export function KeyboardDialog({ title, read, onChange, onClose, secret = false, placeholder }: KeyboardDialogProps) {
  useLayer("choice", true, onClose);
  const text = read();
  return (
    <Dialog title={title} onClose={onClose} className="pad-kb-dialog">
      <div className="pad-kb-preview" role="status" aria-label={`${title}, so far`} data-empty={text === ""}>
        {text === "" ? (placeholder ?? "") : secret ? "•".repeat(text.length) : text}
      </div>
      <Keyboard value={read} onChange={onChange} onSubmit={onClose} onClose={onClose} autoFocus inLayer submitLabel={t("Done")} />
    </Dialog>
  );
}

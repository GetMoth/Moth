import { useReducer, type MouseEvent, type ReactNode, type RefObject } from "react";
import { useDisplay } from "../shell/display";
import { KeyboardDialog } from "./KeyboardDialog";
import { pressedByPad } from "./useStops";
import { setInputValue } from "./useKeyboardFor";

type Field = HTMLInputElement | HTMLTextAreaElement;

/**
 * Makes an ordinary text field work on a pad: A on it opens the on-screen keyboard over the field, which edits the real value
 * through its own `onChange`. On the desktop (and for a mouse click in TV mode) nothing changes. Spread `props` on the field and
 * render `dialog` next to it. The field gets `inputMode="none"` in TV mode so a system keyboard does not open over this one.
 */
export function useTvKeyboard(field: RefObject<Field | null>, title: string, options: { secret?: boolean; placeholder?: string } = {}) {
  const { tv } = useDisplay();
  const [open, toggle] = useReducer((_: boolean, next: boolean) => next, false);
  const read = () => field.current?.value ?? "";
  const write = (next: string) => {
    if (field.current) setInputValue(field.current, next);
  };
  const props = tv
    ? {
        inputMode: "none" as const,
        onClick: (e: MouseEvent<Field>) => {
          if (pressedByPad() && !e.currentTarget.readOnly) toggle(true);
        },
      }
    : {};
  const dialog: ReactNode = open ? <KeyboardDialog title={title} read={read} onChange={write} onClose={() => toggle(false)} secret={options.secret} placeholder={options.placeholder} /> : null;
  return { props, dialog, open: () => toggle(true) };
}

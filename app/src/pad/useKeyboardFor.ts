import { useCallback, type RefObject } from "react";

/** Sets a controlled input's value the way typing does, so its React `onChange` runs. */
export function setInputValue(input: HTMLInputElement | HTMLTextAreaElement, next: string): void {
  const proto = input instanceof HTMLTextAreaElement ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
  Object.getOwnPropertyDescriptor(proto, "value")?.set?.call(input, next);
  input.dispatchEvent(new Event("input", { bubbles: true }));
}

/**
 * Props for `<Keyboard>` that edit an existing text field, whatever state it keeps (the Add game dialog, a shelf name, the
 * first-run handle). The field is read and written through the DOM, so its own `onChange` is the one model.
 * Give the field `inputMode="none"` so a system keyboard does not open over this one.
 */
export function useKeyboardFor(field: RefObject<HTMLInputElement | HTMLTextAreaElement | null>) {
  const onChange = useCallback(
    (next: string) => {
      if (field.current) setInputValue(field.current, next);
    },
    [field],
  );
  const value = useCallback(() => field.current?.value ?? "", [field]);
  return { value, onChange };
}

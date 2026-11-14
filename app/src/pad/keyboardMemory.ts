import { DEFAULT_KEY } from "./keyboardLayout";

let last = DEFAULT_KEY;

/** The key that last had focus, so the keyboard comes back where the person left it. */
export const lastKey = (): string => last;
export const rememberKey = (id: string): void => {
  last = id;
};
export const forgetLastKey = (): void => {
  last = DEFAULT_KEY;
};

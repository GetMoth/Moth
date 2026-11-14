import type { ErrorCode } from "../bindings/ErrorCode";
import type { IpcError } from "../bindings/IpcError";

export class MothError extends Error {
  readonly code: ErrorCode;

  constructor(error: IpcError) {
    super(error.message);
    this.name = "MothError";
    this.code = error.code;
  }
}

const isIpcError = (e: unknown): e is IpcError =>
  typeof e === "object" && e !== null && typeof (e as IpcError).code === "string" && typeof (e as IpcError).message === "string";

/** What the Rust side rejects with becomes a `MothError`; anything else (a plugin, the browser) passes through. */
export const fromIpc = (e: unknown): unknown => (isIpcError(e) ? new MothError(e) : e);

/** The sentence to show a person for any rejection. */
export const messageOf = (e: unknown): string => {
  if (e instanceof Error) return e.message;
  if (isIpcError(e)) return e.message;
  return String(e);
};

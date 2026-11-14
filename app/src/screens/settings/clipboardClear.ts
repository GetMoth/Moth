export const CLIPBOARD_CLEAR_MS = 30_000;

/** Empties the clipboard if it still holds `code`; when the clipboard cannot be read, empties it anyway. */
export async function clearIfHolding(code: string): Promise<void> {
  try {
    const now = await navigator.clipboard.readText().catch(() => null);
    if (now !== null && now !== code) return;
    await navigator.clipboard.writeText("");
  } catch {
    return;
  }
}

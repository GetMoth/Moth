/** Mirrors `moth_core::profile::check_handle`: the Save button stays dim until the handle would be accepted. */
export function handleOk(raw: string, min: number, max: number): boolean {
  const h = raw.trim().replace(/^@+/, "").toLowerCase();
  return h.length >= min && h.length <= max && /^[a-z0-9]([a-z0-9._]*[a-z0-9])?$/.test(h);
}

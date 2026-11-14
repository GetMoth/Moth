/** A colour from Rust or a component as a theme variable: `#rrggbb` becomes `var(--k-rrggbb, #rrggbb)`, which a theme may redefine (see styles/themes/). Anything else passes through. */
export function themed(colour: string): string {
  return /^#[0-9a-fA-F]{6}$/.test(colour) ? `var(--k-${colour.slice(1).toLowerCase()}, ${colour})` : colour;
}

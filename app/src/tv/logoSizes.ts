const u = (n: number) => `calc(${n} * var(--tv-u))`;

/** Logo and tile edges on a TV, in TV pixels (ALIGNMENT 1.3): header, session rows and Log chips, and the sign-in screen. */
export const TV_LOGO = {
  header: { tile: u(40), size: u(24) },
  row: { tile: u(36), size: u(22) },
  signIn: { tile: u(84), size: u(48) },
} as const;

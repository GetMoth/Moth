export function moveProps(unavailable: boolean, move: () => void) {
  return { "aria-disabled": unavailable || undefined, onClick: unavailable ? undefined : move };
}

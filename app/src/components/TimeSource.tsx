import type { TimeBasis } from "../bindings/TimeBasis";

/** The small chip beside a time-left number that names its basis, always with the hours and the length that counts: "32h main story · HowLongToBeat". */
export function TimeSource({ basis }: { basis: TimeBasis }) {
  return (
    <span className="m-source" data-kind={basis.kind} title={basis.label}>
      {basis.label}
    </span>
  );
}

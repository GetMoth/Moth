import { Icon } from "../../components/Icon";

/** The "installed on this computer" mark. Rust writes `label` ("Installed · Steam"); without one it only decorates. */
export function InstalledBadge({ label }: { label?: string | null }) {
  return (
    <span className="lb-installed" role={label ? "img" : undefined} aria-label={label ?? undefined} title={label ?? undefined} aria-hidden={label ? undefined : true}>
      <Icon name="hard-drives" size={12} />
    </span>
  );
}

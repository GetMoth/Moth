import { Icon } from "../../components/Icon";
import { useShell } from "../../shell/context";
import { bellLabel, needCount, useInboxList } from "../../shell/inboxText";

/** One line on Tonight while something waits in Needs you; it opens the bell. */
export function NeedsLine() {
  const { inbox } = useShell();
  const n = needCount(useInboxList());
  if (n === 0) return null;
  return (
    <button type="button" className="tn-needs" onClick={inbox.toggle}>
      <Icon name="bell-ringing" size={16} />
      <span>{bellLabel(n)}</span>
      <Icon name="caret-right" size={16} />
    </button>
  );
}

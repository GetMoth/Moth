import { useEffect, useMemo, useState } from "react";
import { useApi } from "../api";
import type { ReleaseMovedRow } from "../bindings/ReleaseMovedRow";
import { CoverImageSpan } from "../components/CoverArt";
import { useInboxItems, useShell, type InboxItem } from "./context";

const POLL_MS = 60_000;

/** "Release date moved" in Needs you: nothing to decide, so no buttons and no count. Opening the game's card clears it. */
export function useReleaseMovedInbox() {
  const api = useApi();
  const { revision } = useShell();
  const [rows, setRows] = useState<ReleaseMovedRow[]>([]);

  useEffect(() => {
    let live = true;
    const ask = () => {
      api.getReleaseMoved().then((v) => live && setRows(v), () => undefined);
    };
    ask();
    const timer = setInterval(() => void (document.hidden ? undefined : ask()), POLL_MS);
    return () => {
      live = false;
      clearInterval(timer);
    };
  }, [api, revision]);

  const items = useMemo<InboxItem[]>(
    () =>
      rows.map((row) => ({
        id: `release-moved:${row.appid}`,
        kind: row.kind,
        icon: "calendar-dots",
        tone: "var(--c-violet)",
        title: row.text,
        sub: `${row.title} · ${row.source}`,
        leading: <CoverImageSpan name={row.title} appid={row.appid} className="m-inbox-cover" />,
        info: true,
        actions: [],
      })),
    [rows],
  );
  useInboxItems("release-moved", items);
}

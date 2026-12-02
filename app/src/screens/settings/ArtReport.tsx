import { useEffect, useState } from "react";
import { useApi } from "../../api";
import { useShell } from "../../shell/context";

/** "Art: N of M games have covers · K use the generated placeholder", so gaps are visible. Rust writes the line. */
export function ArtReport() {
  const api = useApi();
  const { revision } = useShell();
  const [line, setLine] = useState("");
  useEffect(() => {
    let live = true;
    api.getArtReport().then(
      (text) => live && setLine(text),
      () => undefined,
    );
    return () => {
      live = false;
    };
  }, [api, revision]);
  return line ? (
    <p className="st-note" data-row="art-report">
      {line}
    </p>
  ) : null;
}

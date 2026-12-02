import { useEffect } from "react";
import { useShell, type ShellApi } from "../../shell/context";

/** Tests: hands the shell API to the test on every render. */
export function ShellProbe({ onShell }: { onShell: (api: ShellApi) => void }) {
  const api = useShell();
  useEffect(() => {
    onShell(api);
  });
  return null;
}

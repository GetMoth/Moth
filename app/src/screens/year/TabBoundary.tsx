import { Component, type ErrorInfo, type ReactNode } from "react";
import { useApi } from "../../api";
import { reportProblem } from "../../shell/problems";
import { t } from "../../i18n/t";

type Props = { tab: string; scope: unknown; onProblem: (message: string, detail: string) => void; children: ReactNode };

class Catcher extends Component<Props, { failed: boolean }> {
  state = { failed: false };

  static getDerivedStateFromError() {
    return { failed: true };
  }

  componentDidUpdate(prev: Props, prevState: { failed: boolean }) {
    if (prevState.failed && this.state.failed && prev.scope !== this.props.scope) this.setState({ failed: false });
  }

  componentDidCatch(error: Error, info: ErrorInfo) {
    this.props.onProblem(`Year ${this.props.tab} failed to draw: ${error.message}`, `${error.stack ?? ""}\n${info.componentStack ?? ""}`.trim());
  }

  render() {
    if (!this.state.failed) return this.props.children;
    return (
      <p className="yr-empty" role="alert">
        {t("This chart couldn't be drawn.")}
      </p>
    );
  }
}

/** One tab that throws shows a small notice; the card and the other tabs stay. Keyed by tab so switching away and back tries again; a new `scope` (the view being shown) also tries again. */
export function TabBoundary({ tab, scope, children }: { tab: string; scope: unknown; children: ReactNode }) {
  const api = useApi();
  return (
    <Catcher key={tab} tab={tab} scope={scope} onProblem={(message, detail) => reportProblem(api, message, detail)}>
      {children}
    </Catcher>
  );
}

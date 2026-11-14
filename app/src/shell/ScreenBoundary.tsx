import { Component, type ErrorInfo, type ReactNode } from "react";
import type { MothApi } from "../api/MothApi";
import { Button } from "../components/Button";
import { reportProblem } from "./problems";
import { t } from "../i18n/t";

type BoundaryProps = { api: MothApi; screen: string; onReport: () => void; children: ReactNode };

/** One screen that throws while drawing shows this instead of blanking the whole app. */
export class ScreenBoundary extends Component<BoundaryProps, { failed: boolean }> {
  state = { failed: false };

  static getDerivedStateFromError() {
    return { failed: true };
  }

  componentDidCatch(error: Error, info: ErrorInfo) {
    reportProblem(this.props.api, `${this.props.screen} failed to draw: ${error.message}`, `${error.stack ?? ""}\n${info.componentStack ?? ""}`.trim());
  }

  componentDidUpdate(prev: BoundaryProps, prevState: { failed: boolean }) {
    if (prevState.failed && this.state.failed && prev.screen !== this.props.screen) this.setState({ failed: false });
  }

  render() {
    if (!this.state.failed) return this.props.children;
    return (
      <section className="m-crash" role="alert">
        <h2>{t("This screen hit a problem")}</h2>
        <p>{t("Moth kept a note of it. Try again, or report it so it gets fixed.")}</p>
        <div className="m-crash-actions">
          <Button onClick={() => this.setState({ failed: false })}>{t("Try again")}</Button>
          <Button variant="secondary" icon="paper-plane-tilt" onClick={this.props.onReport}>
            {t("Send a report")}
          </Button>
        </div>
      </section>
    );
  }
}

/** The whole app above its providers: the last net, with a way to try again or reload. */
export class RootBoundary extends Component<{ api: MothApi; children: ReactNode }, { failed: boolean }> {
  state = { failed: false };

  static getDerivedStateFromError() {
    return { failed: true };
  }

  componentDidCatch(error: Error, info: ErrorInfo) {
    reportProblem(this.props.api, `the app failed to draw: ${error.message}`, `${error.stack ?? ""}\n${info.componentStack ?? ""}`.trim());
  }

  render() {
    if (!this.state.failed) return this.props.children;
    return (
      <section className="m-crash" role="alert">
        <h2>{t("Moth hit a problem")}</h2>
        <p>{t("Moth kept a note of it. Try again, or reload the app.")}</p>
        <div className="m-crash-actions">
          <Button onClick={() => this.setState({ failed: false })}>{t("Try again")}</Button>
          <Button variant="secondary" onClick={() => window.location.reload()}>
            {t("Reload")}
          </Button>
        </div>
      </section>
    );
  }
}

type PartProps = { api: MothApi; part: string; children: ReactNode; onFail?: () => void; resetKey?: unknown };

/** A shell part (header, game sheet, dialogs, Rewind, palette, first run) that throws while drawing disappears alone: the rest of the app stays, the problem is recorded, `onFail` releases the state that owns the part, and the part tries again when `resetKey` changes. */
export class PartBoundary extends Component<PartProps, { failed: boolean }> {
  state = { failed: false };

  static getDerivedStateFromError() {
    return { failed: true };
  }

  componentDidCatch(error: Error, info: ErrorInfo) {
    reportProblem(this.props.api, `${this.props.part} failed to draw: ${error.message}`, `${error.stack ?? ""}\n${info.componentStack ?? ""}`.trim());
    this.props.onFail?.();
  }

  componentDidUpdate(prev: PartProps, prevState: { failed: boolean }) {
    if (prevState.failed && this.state.failed && !Object.is(prev.resetKey, this.props.resetKey)) this.setState({ failed: false });
  }

  render() {
    return this.state.failed ? null : this.props.children;
  }
}

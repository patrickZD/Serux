import { Component, type ErrorInfo, type ReactNode } from "react";
import { useTranslation } from "react-i18next";

/** What the reader sees once a child threw: one line and a way to try again. */
function Fallback({ panelClass, onRetry }: { panelClass: string; onRetry: () => void }) {
  const { t } = useTranslation();
  return (
    <div className={`${panelClass} srx-panel-error`} role="alert">
      <p>{t("shell.panelError.text")}</p>
      <button type="button" className="srx-ai__act" onClick={onRetry}>
        {t("shell.panelError.retry")}
      </button>
    </div>
  );
}

interface Props {
  /** Named so the console line says which part of the window threw. */
  name: string;
  /** The classes of what this stands in for, so the pane keeps its width and colours. */
  panelClass: string;
  children: ReactNode;
}

interface State {
  failed: boolean;
}

/**
 * Keeps one crashed part of the window from taking the whole window down
 * (DESIGN.md 3.6). The terminal is drawn outside React, so a React crash used to
 * leave the terminal alone on screen with the panels gone; this keeps the panel's
 * place occupied and offers to render it again.
 */
export class ErrorBoundary extends Component<Props, State> {
  state: State = { failed: false };

  static getDerivedStateFromError(): State {
    return { failed: true };
  }

  componentDidCatch(error: Error, info: ErrorInfo) {
    // The console is where a developer looks; nothing here reaches the model,
    // the audit or the conversation (RL-03).
    console.error(`[serux] ${this.props.name} crashed`, error, info.componentStack);
  }

  private retry = () => {
    this.setState({ failed: false });
  };

  render() {
    if (this.state.failed) {
      return <Fallback panelClass={this.props.panelClass} onRetry={this.retry} />;
    }
    return this.props.children;
  }
}

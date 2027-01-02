import { Component, type ErrorInfo, type ReactNode } from "react";
import { noteBridge, recoveryBridge, telemetryBridge } from "../../lib/bridge";

interface RootErrorBoundaryProps {
  children: ReactNode;
}

interface RootErrorBoundaryState {
  error: Error | null;
}

export class RootErrorBoundary extends Component<
  RootErrorBoundaryProps,
  RootErrorBoundaryState
> {
  state: RootErrorBoundaryState = { error: null };

  static getDerivedStateFromError(error: Error): RootErrorBoundaryState {
    return { error };
  }

  componentDidCatch(error: Error, info: ErrorInfo): void {
    console.error("[DayNote] Unhandled UI error:", error, info.componentStack);
    const stackParts = [error.stack, info.componentStack].filter(
      (part): part is string => Boolean(part?.trim())
    );
    void recoveryBridge.reportFrontendError(
      "RootErrorBoundary",
      error.message || String(error),
      stackParts.length > 0 ? stackParts.join("\n\nComponent Stack:\n") : null
    );
    void telemetryBridge.recordFrontendError(
      "frontend_render_error",
      `RootErrorBoundary:${error.name || "Error"}:${(error.message || "").slice(0, 80)}`
    );
  }

  private handleReload = () => {
    window.location.reload();
  };

  private handleClose = async () => {
    await noteBridge.closeCurrentWindow();
  };

  render() {
    const { error } = this.state;
    if (!error) {
      return this.props.children;
    }

    const isEn =
      typeof navigator !== "undefined" &&
      !navigator.language.toLowerCase().startsWith("zh");

    return (
      <div className="flex h-screen w-screen flex-col overflow-hidden bg-[#FCF6CE] text-[#23201A] select-none">
        <div
          data-tauri-drag-region
          className="flex h-9 shrink-0 items-center justify-between border-b border-[#E7DDB0] px-3 text-xs font-semibold text-[#7A725A]"
        >
          <span data-tauri-drag-region>DayNote</span>
          <button
            type="button"
            onClick={() => void this.handleClose()}
            className="rounded px-1.5 py-0.5 text-[11px] hover:bg-black/5 hover:text-[#23201A]"
          >
            {isEn ? "Close" : "关闭"}
          </button>
        </div>
        <div className="flex flex-1 flex-col items-center justify-center gap-3 p-5 text-center">
          <div className="text-sm font-semibold">
            {isEn ? "Something went wrong in this window" : "当前窗口遇到意外错误"}
          </div>
          <p className="max-w-xs break-words text-xs leading-relaxed text-[#7A725A]">
            {error.message ||
              (isEn
                ? "Your local Markdown files are safe. Reload the window to recover."
                : "你的本地 Markdown 文件不受影响，点击重新加载即可恢复。")}
          </p>
          <div className="mt-1 flex items-center gap-2">
            <button
              type="button"
              onClick={this.handleReload}
              className="inline-flex h-7 items-center justify-center rounded-lg bg-[#E8844E] px-3 text-xs font-semibold text-white shadow-sm transition hover:bg-[#DD763F]"
            >
              {isEn ? "Reload" : "重新加载"}
            </button>
            <button
              type="button"
              onClick={() => void this.handleClose()}
              className="inline-flex h-7 items-center justify-center rounded-lg border border-[#DCCF9C] bg-[#FFFBEA] px-3 text-xs font-medium text-[#23201A] transition hover:bg-[#FFF6D6]"
            >
              {isEn ? "Close Window" : "关闭窗口"}
            </button>
          </div>
        </div>
      </div>
    );
  }
}

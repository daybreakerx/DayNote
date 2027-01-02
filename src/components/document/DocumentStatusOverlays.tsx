import { AlertTriangle, RefreshCw, X } from "lucide-react";
import { type PointerEvent as ReactPointerEvent, useId } from "react";
import { useI18n } from "../../lib/i18n";
import { ModalShell } from "../ui/ModalShell";
import { Tooltip } from "../ui/Tooltip";
import { DOC_THEME } from "./documentUtils";

export interface DocumentStatusBannersProps {
  externalNotice: "modified" | "deleted" | null;
  actionError: string | null;
  onReloadFromDisk: () => void;
  onDismissExternalNotice: () => void;
  onDismissActionError: () => void;
}

export function DocumentStatusBanners({
  externalNotice,
  actionError,
  onReloadFromDisk,
  onDismissExternalNotice,
  onDismissActionError,
}: DocumentStatusBannersProps) {
  const { t } = useI18n();

  return (
    <>
      {externalNotice && (
        <div
          className="flex shrink-0 items-center justify-between gap-2 border-b px-4 py-2 text-xs"
          style={{
            backgroundColor: "rgba(232, 132, 78, 0.11)",
            borderColor: "rgba(232, 132, 78, 0.28)",
            color: "#8A4A24",
          }}
        >
          <div className="flex items-center gap-2">
            <AlertTriangle className="h-3.5 w-3.5 shrink-0" />
            <span>
              {externalNotice === "deleted"
                ? t("doc.externalDeletedBanner")
                : t("doc.externalModifiedBanner")}
            </span>
          </div>
          <div className="flex shrink-0 items-center gap-1.5">
            {externalNotice === "modified" && (
              <button
                type="button"
                onClick={onReloadFromDisk}
                className="inline-flex h-6 items-center gap-1 rounded-md bg-[#E8844E] px-2 text-[11px] font-semibold text-white transition hover:bg-[#DD763F]"
              >
                <RefreshCw className="h-3 w-3" />
                {t("doc.reload")}
              </button>
            )}
            <button
              type="button"
              onClick={onDismissExternalNotice}
              className="inline-flex h-6 items-center rounded-md px-2 text-[11px] font-medium hover:bg-black/5"
            >
              {t("doc.dismiss")}
            </button>
          </div>
        </div>
      )}

      {actionError && (
        <div
          className="flex shrink-0 items-center justify-between gap-2 border-b px-4 py-1.5 text-xs"
          style={{
            backgroundColor: "rgba(220, 38, 38, 0.08)",
            borderColor: "rgba(220, 38, 38, 0.22)",
            color: "#B91C1C",
          }}
        >
          <span className="truncate">{actionError}</span>
          <button
            type="button"
            onClick={onDismissActionError}
            className="rounded p-0.5 hover:bg-black/5"
          >
            <X className="h-3.5 w-3.5" />
          </button>
        </div>
      )}
    </>
  );
}

export interface DocumentUnsavedCloseModalProps {
  open: boolean;
  saving: boolean;
  fileName: string;
  onCancel: () => void;
  onDiscardAndClose: () => void;
  onSaveAndClose: () => void;
}

export function DocumentUnsavedCloseModal({
  open,
  saving,
  fileName,
  onCancel,
  onDiscardAndClose,
  onSaveAndClose,
}: DocumentUnsavedCloseModalProps) {
  const { t } = useI18n();
  const unsavedDialogTitleId = useId();
  const unsavedDialogDescId = useId();

  return (
    <ModalShell
      open={open}
      onClose={onCancel}
      positioning="absolute"
      zIndexClass="z-40"
      isDismissible={!saving}
      ariaLabelledBy={unsavedDialogTitleId}
      ariaDescribedBy={unsavedDialogDescId}
      panelClassName="w-full max-w-sm rounded-xl border p-4 shadow-xl"
      panelStyle={{
        backgroundColor: DOC_THEME.bg,
        borderColor: DOC_THEME.borderStrong,
        color: DOC_THEME.text,
      }}
    >
      <div id={unsavedDialogTitleId} className="text-[14px] font-semibold">
        {t("doc.unsavedDialogTitle")}
      </div>
      <p
        id={unsavedDialogDescId}
        className="mt-1.5 text-xs leading-relaxed"
        style={{ color: DOC_THEME.muted }}
      >
        {t("doc.unsavedDialogDesc", { name: fileName })}
      </p>
      <div className="mt-4 flex items-center justify-end gap-2">
        <button
          type="button"
          disabled={saving}
          onClick={onCancel}
          className="inline-flex h-8 items-center rounded-lg px-3 text-xs font-medium text-[#7A725A] transition hover:bg-black/5 hover:text-[#23201A] disabled:opacity-50"
        >
          {t("common.cancel")}
        </button>
        <button
          type="button"
          disabled={saving}
          onClick={onDiscardAndClose}
          className="inline-flex h-8 items-center rounded-lg border px-3 text-xs font-medium transition hover:bg-black/5 disabled:opacity-50"
          style={{
            borderColor: DOC_THEME.borderStrong,
            color: "#B91C1C",
          }}
        >
          {t("doc.discardChanges")}
        </button>
        <button
          type="button"
          disabled={saving}
          onClick={onSaveAndClose}
          className="inline-flex h-8 items-center rounded-lg bg-[#E8844E] px-3.5 text-xs font-semibold text-white shadow-xs transition hover:bg-[#DD763F] disabled:opacity-60"
        >
          {t("doc.saveAndClose")}
        </button>
      </div>
    </ModalShell>
  );
}

export interface DocumentWidthResizeHandlesProps {
  leftHandleCenter: number;
  rightHandleCenter: number;
  widthDragging: "left" | "right" | null;
  onPointerDown: (side: "left" | "right", event: ReactPointerEvent<HTMLDivElement>) => void;
  onReset: () => void;
}

export function DocumentWidthResizeHandles({
  leftHandleCenter,
  rightHandleCenter,
  widthDragging,
  onPointerDown,
  onReset,
}: DocumentWidthResizeHandlesProps) {
  const { t } = useI18n();

  return (
    <>
      <div
        className="absolute bottom-6 top-6 z-20 flex w-3.5"
        style={{ left: `calc(${leftHandleCenter}px - 0.4375rem)` }}
      >
        <Tooltip
          content={t("doc.resizeWidthHint")}
          side="right"
          disabled={widthDragging !== null}
          wrapperClassName="h-full w-full"
        >
          <div
            role="separator"
            aria-orientation="vertical"
            aria-label={t("doc.resizeWidthHint")}
            onPointerDown={(e) => onPointerDown("left", e)}
            onDoubleClick={onReset}
            className="group flex h-full w-full cursor-ew-resize items-center justify-center select-none"
          >
            <div
              className={`h-14 w-[3px] rounded-full transition-all duration-150 ${
                widthDragging
                  ? "bg-[#E8844E] opacity-90"
                  : "bg-[#B5AC94] opacity-0 group-hover:opacity-75"
              }`}
            />
          </div>
        </Tooltip>
      </div>
      <div
        className="absolute bottom-6 top-6 z-20 flex w-3.5"
        style={{ left: `calc(${rightHandleCenter}px - 0.4375rem)` }}
      >
        <Tooltip
          content={t("doc.resizeWidthHint")}
          side="left"
          disabled={widthDragging !== null}
          wrapperClassName="h-full w-full"
        >
          <div
            role="separator"
            aria-orientation="vertical"
            aria-label={t("doc.resizeWidthHint")}
            onPointerDown={(e) => onPointerDown("right", e)}
            onDoubleClick={onReset}
            className="group flex h-full w-full cursor-ew-resize items-center justify-center select-none"
          >
            <div
              className={`h-14 w-[3px] rounded-full transition-all duration-150 ${
                widthDragging
                  ? "bg-[#E8844E] opacity-90"
                  : "bg-[#B5AC94] opacity-0 group-hover:opacity-75"
              }`}
            />
          </div>
        </Tooltip>
      </div>
    </>
  );
}

export function DocumentFloatingBadge({ label }: { label: string }) {
  return (
    <div
      aria-live="polite"
      className="pointer-events-none absolute bottom-4 right-5 z-30 rounded-full border px-2.5 py-0.5 font-mono text-[11px] font-medium shadow-sm backdrop-blur-xs"
      style={{
        backgroundColor: "rgba(253, 252, 248, 0.92)",
        borderColor: DOC_THEME.borderStrong,
        color: DOC_THEME.text,
      }}
    >
      {label}
    </div>
  );
}

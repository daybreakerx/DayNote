import { useCallback, useEffect, useRef, useState } from "react";

export const DEFAULT_CONFIRM_DELETE_TIMEOUT_MS = 3000;

export interface ConfirmDeleteControllerOptions {
  timeoutMs?: number;
  onChange?: (armed: boolean) => void;
}

export interface ConfirmDeleteController {
  isArmed: () => boolean;
  trigger: (onConfirm: () => void) => boolean;
  reset: () => void;
  dispose: () => void;
}

export function createConfirmDeleteController(
  options: ConfirmDeleteControllerOptions = {}
): ConfirmDeleteController {
  const timeoutMs = options.timeoutMs ?? DEFAULT_CONFIRM_DELETE_TIMEOUT_MS;
  let armed = false;
  let timerId: ReturnType<typeof setTimeout> | null = null;

  const clearTimer = () => {
    if (timerId !== null) {
      clearTimeout(timerId);
      timerId = null;
    }
  };

  const setArmed = (next: boolean) => {
    if (armed === next) return;
    armed = next;
    options.onChange?.(next);
  };

  return {
    isArmed: () => armed,
    trigger: (onConfirm: () => void) => {
      if (!armed) {
        setArmed(true);
        clearTimer();
        timerId = setTimeout(() => {
          timerId = null;
          setArmed(false);
        }, timeoutMs);
        return false;
      }
      clearTimer();
      setArmed(false);
      onConfirm();
      return true;
    },
    reset: () => {
      clearTimer();
      setArmed(false);
    },
    dispose: () => {
      clearTimer();
      armed = false;
    },
  };
}

export interface UseConfirmDeleteOptions {
  resetKey?: unknown;
  timeoutMs?: number;
}

export interface UseConfirmDeleteResult {
  confirmDelete: boolean;
  handleDeleteClick: (onConfirm: () => void) => boolean;
  resetConfirmDelete: () => void;
}

export function useConfirmDelete(
  options: UseConfirmDeleteOptions = {}
): UseConfirmDeleteResult {
  const { resetKey, timeoutMs = DEFAULT_CONFIRM_DELETE_TIMEOUT_MS } = options;
  const [confirmDelete, setConfirmDelete] = useState(false);
  const controllerRef = useRef<ConfirmDeleteController | null>(null);

  if (!controllerRef.current) {
    controllerRef.current = createConfirmDeleteController({
      timeoutMs,
      onChange: setConfirmDelete,
    });
  }

  const prevResetKeyRef = useRef(resetKey);
  useEffect(() => {
    if (Object.is(prevResetKeyRef.current, resetKey)) return;
    prevResetKeyRef.current = resetKey;
    controllerRef.current?.reset();
  }, [resetKey]);

  useEffect(() => {
    return () => {
      controllerRef.current?.dispose();
    };
  }, []);

  const handleDeleteClick = useCallback((onConfirm: () => void) => {
    return controllerRef.current?.trigger(onConfirm) ?? false;
  }, []);

  const resetConfirmDelete = useCallback(() => {
    controllerRef.current?.reset();
  }, []);

  return {
    confirmDelete,
    handleDeleteClick,
    resetConfirmDelete,
  };
}

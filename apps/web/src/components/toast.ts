import type { AlertColor } from '@mui/material';
import type { ReactNode } from 'react';
import { useToastStore } from './toastStore';

export type ToastOptions = {
  action?: ReactNode;
  autoHideDuration?: number | null;
  /** Repeated notifications with this key are grouped and counted. */
  dedupeKey?: string;
  message: string;
  severity?: AlertColor;
};

/** Shows `message` with one severity. */
const withSeverity =
  (severity: AlertColor) =>
  (message: string, options: Omit<ToastOptions, 'message' | 'severity'> = {}) =>
    toast.show({ ...options, message, severity });

/**
 * Imperative notification API for code that cannot use React hooks, including
 * extension bridges. React components should prefer useToast(). Notifications
 * emitted before the UI mounts remain queued.
 */
export const toast = {
  error: withSeverity('error'),
  info: withSeverity('info'),
  show: (options: ToastOptions) => useToastStore.getState().show(options),
  dismiss: (id: number) => useToastStore.getState().dismiss(id),
  success: withSeverity('success'),
  warning: withSeverity('warning'),
};

import { z } from 'zod';
import {
  extensionRunFailures,
  extensionRunResultOutcomes,
  extensionRunSelectionScopes,
  extensionRunStatuses,
} from './constants';

/**
 * Optional, extension-reported domain outcome. Execution status stays
 * separate: a completed run can still report per-record failures.
 */
const progressSchema = z.record(z.string(), z.unknown());

export const extensionRunSchema = z.object({
  id: z.uuid(),
  extension_id: z.string().min(1),
  contribution_id: z.string().nullable(),
  operation_id: z.string().min(1),
  status: z.enum(extensionRunStatuses),
  progress: progressSchema,
  failure: z.enum(extensionRunFailures).nullable(),
  /** The extension's own explanation of a failed run, shown as written. */
  failure_message: z.string().nullable().optional(),
  can_cancel: z.boolean(),
  scope: z.enum(extensionRunSelectionScopes),
  selection_count: z.number().int().nonnegative(),
  blueprint_id: z.uuid().nullable(),
  blueprint_version: z.number().int().positive().nullable(),
  context_id: z.uuid().nullable(),
  created_at: z.string(),
  completed_at: z.string().nullable(),
  cancelled_at: z.string().nullable(),
  outputs_expire_at: z.string().nullable(),
  outputs_expired: z.boolean(),
  /** Whether the signed-in user started the run. */
  initiated_by_me: z.boolean(),
});
export type ExtensionRun = z.infer<typeof extensionRunSchema>;

const extensionRunArtifactSchema = z.object({
  id: z.uuid(),
  name: z.string().nullable(),
  media_type: z.string(),
  content_length: z.number().int().nonnegative(),
  completed_at: z.string().nullable(),
});

export const extensionRunDetailSchema = extensionRunSchema.extend({
  artifacts: z.array(extensionRunArtifactSchema),
});
export type ExtensionRunDetail = z.infer<typeof extensionRunDetailSchema>;

export const startedExtensionRunSchema = z.object({ run_id: z.uuid() });

/** Optional counts an extension may report for its domain outcome. */
export const runOutcomeSchema = z.object({
  succeeded: z.number().int().nonnegative().optional(),
  failed: z.number().int().nonnegative().optional(),
  skipped: z.number().int().nonnegative().optional(),
});
export const runProgressCountsSchema = z.object({
  completed: z.number().int().nonnegative(),
  total: z.number().int().positive(),
});

/** One record's result, as an extension may report it in `progress.results`. */
const runResultSchema = z.object({
  record_id: z.string().min(1).optional(),
  outcome: z.enum(extensionRunResultOutcomes),
  message: z.string().optional(),
});
export type ExtensionRunResult = z.infer<typeof runResultSchema>;

/** The well-formed entries of `progress.results`; others are ignored. */
export const runResults = (progress: Record<string, unknown>) =>
  Array.isArray(progress.results)
    ? progress.results.flatMap((item) => {
        const result = runResultSchema.safeParse(item);
        return result.success ? [result.data] : [];
      })
    : [];

/** The records a finished run reports as failed, with their reasons. */
export const failedRunResults = (progress: Record<string, unknown>) =>
  runResults(progress).filter(
    (result) => result.outcome === extensionRunResultOutcomes.failed,
  );

/** How many records the extension counted as failed. */
export const failedRunCount = (progress: Record<string, unknown>) => {
  const outcome = runOutcomeSchema.safeParse(progress.outcome);
  return Math.max(
    outcome.success ? (outcome.data.failed ?? 0) : 0,
    failedRunResults(progress).length,
  );
};

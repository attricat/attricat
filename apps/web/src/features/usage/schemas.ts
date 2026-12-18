import { z } from 'zod';
import { usageStates } from './constants';

const meterUsageSchema = z.object({
  used: z.number().int(),
  limit: z.number().int().nullable(),
  allowed: z.number().int().nullable(),
  state: z.enum([
    usageStates.ok,
    usageStates.warning,
    usageStates.overLimit,
    usageStates.blocked,
  ]),
  exceeded_at: z.string().datetime({ offset: true }).nullable(),
  grace_ends_at: z.string().datetime({ offset: true }).nullable(),
});
export type MeterUsage = z.infer<typeof meterUsageSchema>;

export const workspaceUsageSchema = z.object({
  records: meterUsageSchema,
  files: meterUsageSchema,
  reconciled_at: z.string().datetime({ offset: true }).nullable(),
});
export type WorkspaceUsage = z.infer<typeof workspaceUsageSchema>;

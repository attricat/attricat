import { z } from 'zod';
import { itemsResponseSchema } from '../../api/listResponse';

export const backgroundProcessingStatusSchema = itemsResponseSchema(
  z.object({
    kind: z.string(),
    queued: z.number().int().nonnegative(),
    running: z.number().int().nonnegative(),
    failed: z.number().int().nonnegative(),
    expired_leases: z.number().int().nonnegative(),
    oldest_due_seconds: z.number().nonnegative().nullable(),
  }),
);

export type BackgroundProcessingStatus = z.infer<
  typeof backgroundProcessingStatusSchema
>;

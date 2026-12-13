import { z } from 'zod';
import { attributeFilterOperators } from './constants';

// Apart from `schemas.ts` so the Explorer's route search validation does not
// build every record schema at start-up.
const attributeFilterOperatorSchema = z.enum(attributeFilterOperators);
export const recordSearchFilterSchema = z
  .object({
    field: z.string().min(1),
    operator: attributeFilterOperatorSchema,
    value: z.union([z.string(), z.number().finite(), z.boolean()]),
  })
  .refine(
    (filter) =>
      filter.operator !== attributeFilterOperators.isSet ||
      typeof filter.value === 'boolean',
    {
      message: 'Presence filters require a boolean value',
      path: ['value'],
    },
  );

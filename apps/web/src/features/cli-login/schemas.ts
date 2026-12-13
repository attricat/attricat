import { z } from 'zod';
import { cliLoginDecisions } from './constants';

export const cliLoginRequestSchema = z.object({
  user_code: z.string(),
  client_name: z.string(),
  listening: z.boolean(),
  decision: z.enum(cliLoginDecisions).nullable(),
  expires_at: z.string(),
});

export const cliLoginDecidedSchema = z.object({
  redirect_url: z.string().nullable(),
});

export type CliLoginRequest = z.infer<typeof cliLoginRequestSchema>;

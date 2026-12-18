export const usageQueryKeys = {
  all: () => ['usage'] as const,
  workspace: () => [...usageQueryKeys.all(), 'workspace'] as const,
} as const;

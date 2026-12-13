export const cliLoginQueryKeys = {
  all: () => ['cli-login'] as const,
  request: (userCode: string) =>
    [...cliLoginQueryKeys.all(), 'request', userCode] as const,
} as const;

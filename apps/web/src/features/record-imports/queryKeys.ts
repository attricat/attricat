export const recordImportQueryKeys = {
  all: () => ['record-imports'] as const,
  list: (blueprint: string) =>
    [...recordImportQueryKeys.all(), 'list', blueprint] as const,
  detail: (id: string) =>
    [...recordImportQueryKeys.all(), 'detail', id] as const,
  options: (blueprint: string) =>
    [...recordImportQueryKeys.all(), 'options', blueprint] as const,
} as const;

const root = ['extension-failures'] as const;
/** Stands for every extension in a workspace-wide list's key. */
const everyExtension = '*';

export const extensionFailureQueryKeys = {
  all: root,
  runs: (extensionId?: string) =>
    [...root, extensionId ?? everyExtension, 'runs'] as const,
  deliveries: (extensionId?: string) =>
    [...root, extensionId ?? everyExtension, 'deliveries'] as const,
};

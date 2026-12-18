/** Marks the keys of undo previews. */
export const undoQueryKeyPart = 'undo';

export const solutionPackQueryKeys = {
  all: ['solution-packs'] as const,
  catalog: () => [...solutionPackQueryKeys.all, 'catalog'] as const,
  install: (id: string) =>
    [...solutionPackQueryKeys.all, 'install', id] as const,
  plan: (id: string) => [...solutionPackQueryKeys.all, 'plan', id] as const,
  applications: () => [...solutionPackQueryKeys.all, 'applications'] as const,
  application: (id: string) =>
    [...solutionPackQueryKeys.applications(), id] as const,
  undo: (id: string, includePrerequisites: boolean) =>
    [
      ...solutionPackQueryKeys.application(id),
      undoQueryKeyPart,
      includePrerequisites,
    ] as const,
};

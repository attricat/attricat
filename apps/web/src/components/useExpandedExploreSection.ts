import { useQuery } from '@tanstack/react-query';
import { useState } from 'react';
import { sessionOptions } from '../features/auth/queryOptions';
import { readStored, storageAreas, writeStored } from './browserStorage';

const storageKeyPrefix = 'attricat.explore-navigation.expanded';

const storageKey = (workspaceId: string) =>
  `${storageKeyPrefix}.${workspaceId}`;

/**
 * The one Explore sidebar section shown open; every other section is
 * collapsed. This browser remembers the last one opened, per workspace, by
 * name, so renaming it collapses it.
 */
export const useExpandedExploreSection = () => {
  const workspaceId = useQuery(sessionOptions()).data?.workspace_id;
  // Keyed by workspace, so switching workspaces reads that one's section.
  const [state, setState] = useState<{
    workspaceId: string | undefined;
    expanded: string | null;
  }>({ workspaceId: undefined, expanded: null });
  const expanded =
    state.workspaceId === workspaceId
      ? state.expanded
      : workspaceId
        ? readStored(storageAreas.local, storageKey(workspaceId))
        : null;
  /** Opens a section and closes the open one, or closes it if it is open. */
  const toggle = (section: string) => {
    const next = expanded === section ? null : section;
    setState({ workspaceId, expanded: next });
    if (workspaceId)
      writeStored(storageAreas.local, storageKey(workspaceId), next);
  };
  return { expanded, toggle };
};

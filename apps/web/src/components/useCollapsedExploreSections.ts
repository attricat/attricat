import { useQuery } from '@tanstack/react-query';
import { useState } from 'react';
import { z } from 'zod';
import { sessionOptions } from '../features/auth/queryOptions';
import {
  readStoredJson,
  storageAreas,
  writeStored,
  writeStoredJson,
} from './browserStorage';

const storageKeyPrefix = 'attricat.explore-navigation.collapsed';
const collapsedSectionsSchema = z.array(z.string());

const storageKey = (workspaceId: string) =>
  `${storageKeyPrefix}.${workspaceId}`;

/**
 * The Explore sidebar sections this browser keeps collapsed, per workspace.
 * Sections are remembered by name, so renaming one opens it again.
 */
export const useCollapsedExploreSections = () => {
  const workspaceId = useQuery(sessionOptions()).data?.workspace_id;
  // Keyed by workspace, so switching workspaces reads that one's sections.
  const [state, setState] = useState<{
    workspaceId: string | undefined;
    collapsed: ReadonlySet<string>;
  }>({ workspaceId: undefined, collapsed: new Set() });
  const collapsed =
    state.workspaceId === workspaceId
      ? state.collapsed
      : new Set(
          workspaceId
            ? (readStoredJson(
                storageAreas.local,
                storageKey(workspaceId),
                collapsedSectionsSchema,
              ) ?? [])
            : [],
        );
  const toggle = (section: string) => {
    const next = new Set(collapsed);
    if (!next.delete(section)) next.add(section);
    setState({ workspaceId, collapsed: next });
    if (!workspaceId) return;
    if (next.size)
      writeStoredJson(storageAreas.local, storageKey(workspaceId), [...next]);
    else writeStored(storageAreas.local, storageKey(workspaceId), null);
  };
  return { collapsed, toggle };
};

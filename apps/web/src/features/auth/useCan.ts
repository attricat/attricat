import { useQueries, useQuery, type QueryClient } from '@tanstack/react-query';
import { useMemo } from 'react';
import { checkAccess, maxAccessTargets, type Session } from './api';
import { authQueryKeys } from './queryKeys';
import { sessionOptions } from './queryOptions';
import { type AccessTargetKind } from './capabilities';

export type Capability = keyof NonNullable<Session['capabilities']>;

/** The permission code a capability reports, e.g. `records.write`. */
const permissionCode = (capability: Capability) =>
  capability.replace(/_([a-z]+)$/, '.$1');

/** The server's answer to which of `ids` the caller holds `permission` on. */
const accessQuery = (
  permission: string,
  kind: AccessTargetKind,
  ids: readonly string[],
) => ({
  queryKey: authQueryKeys.access(permission, kind, ids),
  queryFn: () => checkAccess(permission, kind, ids),
});

const useWorkspaceCapability = (capability: Capability) =>
  useQuery({
    ...sessionOptions(),
    select: (session) =>
      session ? session.capabilities?.[capability] === true : null,
  });

/**
 * Whether the signed-in caller holds a workspace-wide capability. It is
 * `false` while the session loads, so callers that render a refusal must also
 * wait for the session query. The server still authorizes every request.
 */
export const useCan = (capability: Capability) =>
  useWorkspaceCapability(capability).data === true;

/**
 * Whether the caller holds `capability` on each of `ids`, counting grants
 * scoped to records, blueprint families and context subtrees. Targets are
 * checked with the server only when the caller lacks the workspace-wide
 * grant, and count as refused until that check answers.
 */
export const useAccess = (
  capability: Capability,
  kind: AccessTargetKind,
  ids: readonly string[],
) => {
  const workspace = useWorkspaceCapability(capability);
  const everywhere = workspace.data === true;
  const key = [...new Set(ids)].sort().join();
  const chunks = useMemo(() => {
    const unique = key ? key.split(',') : [];
    return Array.from(
      { length: Math.ceil(unique.length / maxAccessTargets) },
      (_, index) =>
        unique.slice(index * maxAccessTargets, (index + 1) * maxAccessTargets),
    );
  }, [key]);
  const permission = permissionCode(capability);
  const scoped = useQueries({
    queries: chunks.map((chunk) => ({
      ...accessQuery(permission, kind, chunk),
      enabled: workspace.data === false,
    })),
  });
  const granted = new Set(scoped.flatMap((query) => query.data?.granted ?? []));
  return {
    can: (id: string | undefined) =>
      id !== undefined && (everywhere || granted.has(id)),
    isPending:
      workspace.isPending ||
      (workspace.data === false && scoped.some((query) => query.isPending)),
  };
};

/**
 * Whether the caller holds `capability` on one target, outside React: the
 * same session and access checks `useAccess` makes, through the same cache.
 */
export const fetchCanOn = async (
  queryClient: QueryClient,
  capability: Capability,
  kind: AccessTargetKind,
  id: string,
) => {
  const session = await queryClient.fetchQuery(sessionOptions());
  if (session?.capabilities?.[capability] === true) return true;
  if (!session) return false;
  const { granted } = await queryClient.fetchQuery(
    accessQuery(permissionCode(capability), kind, [id]),
  );
  return granted.includes(id);
};

/** Whether the caller holds `capability` on one target; see `useAccess`. */
export const useCanOn = (
  capability: Capability,
  kind: AccessTargetKind,
  id: string | undefined,
) => useAccess(capability, kind, id ? [id] : []).can(id);

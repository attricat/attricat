import { useQuery } from '@tanstack/react-query';
import { useEffect, useMemo } from 'react';
import { z } from 'zod';
import {
  readStoredJson,
  storageAreas,
  writeStoredJson,
} from '../../components/browserStorage';
import { sessionOptions } from '../auth/queryOptions';
import { blueprintViewsStorageKeyPrefix } from './constants';

type Viewer = { user_id: string; workspace_id: string };

/** When each blueprint was last viewed, as UTC instants by blueprint code. */
const blueprintViewsSchema = z.record(z.string(), z.iso.datetime());
type BlueprintViews = z.infer<typeof blueprintViewsSchema>;

const storageKey = ({ user_id, workspace_id }: Viewer) =>
  `${blueprintViewsStorageKeyPrefix}${workspace_id}.${user_id}`;

const readBlueprintViews = (viewer: Viewer): BlueprintViews =>
  readStoredJson(
    storageAreas.local,
    storageKey(viewer),
    blueprintViewsSchema,
  ) ?? {};

/**
 * When the signed-in person last viewed each blueprint in the Explorer. Only
 * this browser knows, so a blueprint without an entry may have been viewed
 * elsewhere.
 */
export const useBlueprintViews = (): BlueprintViews => {
  const { data: session } = useQuery(sessionOptions());
  const userId = session?.user_id;
  const workspaceId = session?.workspace_id;
  return useMemo(
    () =>
      userId && workspaceId
        ? readBlueprintViews({ user_id: userId, workspace_id: workspaceId })
        : {},
    [userId, workspaceId],
  );
};

/** Remembers that the signed-in person views `blueprintCode` now, if any. */
export const useRecordBlueprintView = (blueprintCode: string | undefined) => {
  const { data: session } = useQuery(sessionOptions());
  const userId = session?.user_id;
  const workspaceId = session?.workspace_id;
  useEffect(() => {
    if (!blueprintCode || !userId || !workspaceId) return;
    const viewer = { user_id: userId, workspace_id: workspaceId };
    writeStoredJson(storageAreas.local, storageKey(viewer), {
      ...readBlueprintViews(viewer),
      [blueprintCode]: new Date().toISOString(),
    });
  }, [blueprintCode, userId, workspaceId]);
};

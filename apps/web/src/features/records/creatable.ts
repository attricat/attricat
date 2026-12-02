import { useQueries } from '@tanstack/react-query';
import type { BlueprintWithAttributes } from './api';
import { movementManagedCodes } from './movements';
import { blueprintByCodeOptions } from './queryOptions';
import {
  enterableOnCreate,
  withFillableReadonlyAttributes,
} from './enterableAttributes';

/**
 * Whether a person has anything to fill in on a create form of `blueprint`.
 * A blueprint whose every field is generated, a balance, set by a movement
 * or otherwise read-only, such as a stock level that receipts create, is
 * only ever created by the server.
 */
export const offersCreate = (blueprint: BlueprintWithAttributes) =>
  enterableOnCreate(
    withFillableReadonlyAttributes(blueprint, []).attributes,
    {},
    movementManagedCodes(blueprint.blueprint.movements),
  ).length > 0;

/**
 * Which of `codes` offer a create form, by code. A blueprint still loading,
 * or that could not be read, is left out, so callers keep offering it.
 */
export const useCreatableBlueprints = (
  codes: readonly string[],
  enabled = true,
): ReadonlyMap<string, boolean> => {
  const results = useQueries({
    queries: codes.map((code) => ({
      ...blueprintByCodeOptions(code),
      enabled,
    })),
  });
  return new Map(
    codes.flatMap((code, index) => {
      const blueprint = results[index]?.data;
      return blueprint ? [[code, offersCreate(blueprint)] as const] : [];
    }),
  );
};

/** Whether `code` may be offered for creating; true until it is known. */
export const mayCreate = (
  creatable: ReadonlyMap<string, boolean>,
  code: string,
) => creatable.get(code) !== false;

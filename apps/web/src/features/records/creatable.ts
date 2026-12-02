import { useQueries } from '@tanstack/react-query';
import type { BlueprintWithAttributes } from './api';
import { movementManagedCodes } from './movements';
import { blueprintByCodeOptions } from './queryOptions';
import {
  enterableOnCreate,
  withFillableReadonlyAttributes,
} from './enterableAttributes';

/** The attributes a create form of `blueprint` lets a person fill in. */
const enterableCodes = (blueprint: BlueprintWithAttributes) =>
  new Set(
    enterableOnCreate(
      withFillableReadonlyAttributes(blueprint, []).attributes,
      {},
      movementManagedCodes(blueprint.blueprint.movements),
    ).map((attribute) => attribute.code),
  );

/**
 * Whether a create form of `blueprint` is offered on its own. A blueprint
 * whose every field is generated, a balance, set by a movement or otherwise
 * read-only, such as a stock level that receipts create, is only ever
 * created by the server. Records that are part of another record, such as
 * a document's lines, are created on their owner's form.
 */
export const offersCreate = (blueprint: BlueprintWithAttributes) =>
  !blueprint.owner && enterableCodes(blueprint).size > 0;

/**
 * Whether a create form of `blueprint` is offered with its relationship
 * `field` already set, as a New action on the linked record's page does:
 * only when the form is offered at all and takes `field`, which a
 * movement-managed or other read-only relationship it does not.
 */
export const offersLinkedCreate = (
  blueprint: BlueprintWithAttributes,
  field: string,
) => offersCreate(blueprint) && enterableCodes(blueprint).has(field);

/**
 * The blueprints of `codes`, by code. A blueprint still loading, or that
 * could not be read, is left out.
 */
const useBlueprints = (codes: readonly string[], enabled: boolean) => {
  const unique = [...new Set(codes)];
  const results = useQueries({
    queries: unique.map((code) => ({
      ...blueprintByCodeOptions(code),
      enabled,
    })),
  });
  return new Map(
    unique.flatMap((code, index) => {
      const blueprint = results[index]?.data;
      return blueprint ? [[code, blueprint] as const] : [];
    }),
  );
};

/**
 * Which of `codes` offer a create form, by code. A blueprint still loading,
 * or that could not be read, is left out, so callers keep offering it.
 */
export const useCreatableBlueprints = (
  codes: readonly string[],
  enabled = true,
): ReadonlyMap<string, boolean> =>
  new Map(
    [...useBlueprints(codes, enabled)].map(([code, blueprint]) => [
      code,
      offersCreate(blueprint),
    ]),
  );

/** Whether `code` may be offered for creating; true until it is known. */
export const mayCreate = (
  creatable: ReadonlyMap<string, boolean>,
  code: string,
) => creatable.get(code) !== false;

/** A record of `source_blueprint` created with `field` set. */
type LinkedCreateTarget = { source_blueprint: string; field: string };

/**
 * Whether each of `targets` may be offered as a New action that sets its
 * relationship; see {@link offersLinkedCreate}. False until the source
 * blueprint is read, so actions for records created only with their owner,
 * such as a document's lines, never show for a moment.
 */
export const useLinkedCreatable = (
  targets: readonly LinkedCreateTarget[],
  enabled = true,
) => {
  const blueprints = useBlueprints(
    targets.map((target) => target.source_blueprint),
    enabled,
  );
  return ({ source_blueprint, field }: LinkedCreateTarget) => {
    const blueprint = blueprints.get(source_blueprint);
    return blueprint !== undefined && offersLinkedCreate(blueprint, field);
  };
};

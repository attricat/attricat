import { useQueries, useQuery } from '@tanstack/react-query';
import { useMemo } from 'react';
import { parse } from 'yaml';
import { z } from 'zod';
import { isJsonObject } from '../../api/jsonObject';
import {
  blueprintCatalogueOptions,
  blueprintRevisionOptions,
} from '../blueprints/queryOptions';
import { lexiconText } from '../lexicon/lexicon';
import { attributePathSeparator } from '../definition-editor/constants';
import { definitionKeys } from './constants';
import {
  parseVisualBlueprint,
  type VisualAttribute,
  type VisualBlueprint,
} from './visualModel';

const includeSchema = z.looseObject({
  alias: z.string(),
  code: z.string(),
  version: z.number().int(),
});
type Include = z.infer<typeof includeSchema>;

/** Where an attribute selected with `from` is defined, as far as known. */
export type IncludedAttribute = {
  /** The mixin's blueprint ID, to link to; absent while unknown. */
  blueprintId?: string;
  /** The mixin's name, or its code while unknown. */
  mixinName: string;
  /** The mixin revision the include pins. */
  version?: number;
  /** The attribute's code in the mixin. */
  code: string;
  /** The attribute as that revision defines it; absent while unknown. */
  attribute?: VisualAttribute;
};

/**
 * The includes of a blueprint definition that can be read. Each is read on
 * its own, so one being typed does not hide the others.
 */
const includesOf = (definition: string): Include[] => {
  let root: unknown;
  try {
    root = parse(definition);
  } catch {
    return [];
  }
  const includes = isJsonObject(root) ? root[definitionKeys.includes] : [];
  return Array.isArray(includes)
    ? includes.flatMap((include) => {
        const read = includeSchema.safeParse(include);
        return read.success ? [read.data] : [];
      })
    : [];
};

/** Splits `from` (`alias.code`) into the include's alias and the code. */
const splitFrom = (from: string) => {
  const separator = from.indexOf(attributePathSeparator);
  return separator < 0
    ? undefined
    : { alias: from.slice(0, separator), code: from.slice(separator + 1) };
};

/** An include of the blueprint, with the mixin revision it pins once read. */
type PinnedMixin = {
  include: Include;
  /** The mixin's blueprint ID; absent while unknown. */
  blueprintId?: string;
  name?: string;
  attributes?: readonly VisualAttribute[];
};

/** Each include of the blueprint by alias, with the revision it pins. */
const usePinnedMixins = (
  definition: string,
): ReadonlyMap<string, PinnedMixin> => {
  const includes = useMemo(() => includesOf(definition), [definition]);
  const catalogue = useQuery({
    ...blueprintCatalogueOptions(),
    enabled: includes.length > 0,
  });
  const idOf = (code: string) =>
    catalogue.data?.find((entry) => entry.code === code)?.id;
  // Combined, the revisions keep their identity while their data does.
  const revisions = useQueries({
    combine: (results) => results.map(({ data }) => data),
    queries: includes.map(({ code, version }) =>
      blueprintRevisionOptions(idOf(code), version),
    ),
  });
  return useMemo(
    () =>
      new Map(
        includes.map((include, index) => {
          const pinned = revisions[index]?.blueprint;
          const read = pinned && parseVisualBlueprint(pinned.definition);
          return [
            include.alias,
            {
              attributes:
                read && 'blueprint' in read
                  ? read.blueprint.attributes
                  : undefined,
              blueprintId: catalogue.data?.find(
                (entry) => entry.code === include.code,
              )?.id,
              include,
              name: pinned && lexiconText(pinned.name),
            },
          ];
        }),
      ),
    [catalogue.data, includes, revisions],
  );
};

/**
 * Finds the mixin attribute that `from` (`alias.code`) selects, through the
 * blueprint's `includes`, in the mixin revision the include pins.
 */
export const useIncludedAttribute = (
  definition: string,
  from: string | undefined,
): IncludedAttribute | undefined => {
  const mixins = usePinnedMixins(definition);
  const selected = from ? splitFrom(from) : undefined;
  if (!selected) return undefined;
  const mixin = mixins.get(selected.alias);
  return {
    attribute: mixin?.attributes?.find(({ code }) => code === selected.code),
    blueprintId: mixin?.blueprintId,
    code: selected.code,
    mixinName: mixin?.name ?? mixin?.include.code ?? selected.alias,
    version: mixin?.include.version,
  };
};

/**
 * The blueprint with each attribute it selects from a mixin named as the
 * pinned mixin revision names it, so lists show its label, not its code.
 */
export const useMixinLabels = <Parsed extends object>(
  definition: string,
  parsed: Parsed | { blueprint: VisualBlueprint },
): typeof parsed => {
  const mixins = usePinnedMixins(definition);
  return useMemo(() => {
    if (!('blueprint' in parsed) || mixins.size === 0) return parsed;
    const nameOf = (from: string) => {
      const selected = splitFrom(from);
      return selected
        ? mixins
            .get(selected.alias)
            ?.attributes?.find(({ code }) => code === selected.code)?.name
        : undefined;
    };
    return {
      ...parsed,
      blueprint: {
        ...parsed.blueprint,
        attributes: parsed.blueprint.attributes.map((attribute) => {
          const name =
            attribute.from && !attribute.name && nameOf(attribute.from);
          return name ? { ...attribute, name } : attribute;
        }),
      },
    };
  }, [mixins, parsed]);
};

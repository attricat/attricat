import { useQueries, useQuery } from '@tanstack/react-query';
import { useMemo } from 'react';
import { parse } from 'yaml';
import { z } from 'zod';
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

const includesSchema = z.object({
  [definitionKeys.includes]: z.array(
    z.looseObject({
      alias: z.string(),
      code: z.string(),
      version: z.number().int(),
    }),
  ),
});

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

/** The includes of a blueprint definition, as far as they can be read. */
const includesOf = (definition: string) => {
  try {
    return (
      includesSchema.safeParse(parse(definition)).data?.[
        definitionKeys.includes
      ] ?? []
    );
  } catch {
    return [];
  }
};

/** The include `alias` names in a blueprint definition, if it has one. */
const includeOf = (definition: string, alias: string) =>
  includesOf(definition).find((include) => include.alias === alias);

/** Splits `from` (`alias.code`) into the include's alias and the code. */
const splitFrom = (from: string) => {
  const separator = from.indexOf(attributePathSeparator);
  return separator < 0
    ? undefined
    : { alias: from.slice(0, separator), code: from.slice(separator + 1) };
};

/**
 * Finds the mixin attribute that `from` (`alias.code`) selects, through the
 * blueprint's `includes`, in the mixin revision the include pins.
 */
export const useIncludedAttribute = (
  definition: string,
  from: string | undefined,
): IncludedAttribute | undefined => {
  const selected = useMemo(() => (from ? splitFrom(from) : undefined), [from]);
  const include = useMemo(
    () => (selected ? includeOf(definition, selected.alias) : undefined),
    [definition, selected],
  );
  const catalogue = useQuery({
    ...blueprintCatalogueOptions(),
    enabled: Boolean(include),
  });
  const mixin = include
    ? catalogue.data?.find(({ code }) => code === include.code)
    : undefined;
  const revision = useQuery(
    blueprintRevisionOptions(mixin?.id, include?.version),
  );
  return useMemo(() => {
    if (!selected) return undefined;
    const pinned = revision.data?.blueprint;
    const parsed = pinned && parseVisualBlueprint(pinned.definition);
    return {
      attribute:
        parsed && 'blueprint' in parsed
          ? parsed.blueprint.attributes.find(
              ({ code }) => code === selected.code,
            )
          : undefined,
      blueprintId: mixin?.id,
      code: selected.code,
      mixinName: pinned
        ? lexiconText(pinned.name)
        : (include?.code ?? selected.alias),
      version: include?.version,
    };
  }, [include, mixin?.id, revision.data, selected]);
};

/**
 * The blueprint with each attribute it selects from a mixin named as the
 * pinned mixin revision names it, so lists show its label, not its code.
 */
export const useMixinLabels = <Parsed extends object>(
  definition: string,
  parsed: Parsed | { blueprint: VisualBlueprint },
): typeof parsed => {
  const includes = useMemo(() => includesOf(definition), [definition]);
  const catalogue = useQuery({
    ...blueprintCatalogueOptions(),
    enabled: includes.length > 0,
  });
  // Combined, the revisions keep their identity while their data does.
  const revisions = useQueries({
    combine: (results) => results.map(({ data }) => data),
    queries: includes.map(({ code, version }) =>
      blueprintRevisionOptions(
        catalogue.data?.find((entry) => entry.code === code)?.id,
        version,
      ),
    ),
  });
  const names = useMemo(() => {
    const byFrom = new Map<string, string>();
    includes.forEach(({ alias }, index) => {
      const pinned = revisions[index]?.blueprint;
      const read = pinned && parseVisualBlueprint(pinned.definition);
      if (!read || !('blueprint' in read)) return;
      for (const { code, name } of read.blueprint.attributes)
        if (name) byFrom.set(`${alias}${attributePathSeparator}${code}`, name);
    });
    return byFrom;
  }, [includes, revisions]);
  return useMemo(() => {
    if (!('blueprint' in parsed) || names.size === 0) return parsed;
    return {
      ...parsed,
      blueprint: {
        ...parsed.blueprint,
        attributes: parsed.blueprint.attributes.map((attribute) => {
          const name = attribute.from && names.get(attribute.from);
          return name && !attribute.name ? { ...attribute, name } : attribute;
        }),
      },
    };
  }, [names, parsed]);
};

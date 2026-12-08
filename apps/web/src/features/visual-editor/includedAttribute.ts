import { useQuery } from '@tanstack/react-query';
import { useMemo } from 'react';
import { parse } from 'yaml';
import { z } from 'zod';
import { blueprintCatalogueOptions } from '../blueprints/queryOptions';
import { lexiconText } from '../lexicon/lexicon';
import { attributePathSeparator } from '../definition-editor/constants';
import { definitionKeys } from './constants';
import { parseVisualBlueprint, type VisualAttribute } from './visualModel';

const includesSchema = z.object({
  [definitionKeys.includes]: z.array(
    z.looseObject({ alias: z.string(), code: z.string() }),
  ),
});

/** Where an attribute selected with `from` is defined, as far as known. */
export type IncludedAttribute = {
  /** The mixin's blueprint ID, to link to; absent while unknown. */
  blueprintId?: string;
  /** The mixin's name, or its code while unknown. */
  mixinName: string;
  /** The attribute's code in the mixin. */
  code: string;
  /** The attribute as the mixin defines it; absent while unknown. */
  attribute?: VisualAttribute;
};

const includedCode = (definition: string, alias: string) => {
  try {
    return includesSchema
      .safeParse(parse(definition))
      .data?.[definitionKeys.includes].find(
        (include) => include.alias === alias,
      )?.code;
  } catch {
    return undefined;
  }
};

/**
 * Finds the mixin attribute that `from` (`alias.code`) selects, through the
 * blueprint's `includes`, in the latest revision of that mixin.
 */
export const useIncludedAttribute = (
  definition: string,
  from: string | undefined,
): IncludedAttribute | undefined => {
  const catalogue = useQuery(blueprintCatalogueOptions());
  return useMemo(() => {
    if (!from) return undefined;
    const separator = from.indexOf(attributePathSeparator);
    if (separator < 0) return undefined;
    const alias = from.slice(0, separator);
    const code = from.slice(separator + 1);
    const mixinCode = includedCode(definition, alias) ?? alias;
    const mixin = catalogue.data?.find((entry) => entry.code === mixinCode);
    const parsed = mixin && parseVisualBlueprint(mixin.definition);
    return {
      attribute:
        parsed && 'blueprint' in parsed
          ? parsed.blueprint.attributes.find(
              (attribute) => attribute.code === code,
            )
          : undefined,
      blueprintId: mixin?.id,
      code,
      mixinName: mixin ? lexiconText(mixin.name) : mixinCode,
    };
  }, [catalogue.data, definition, from]);
};

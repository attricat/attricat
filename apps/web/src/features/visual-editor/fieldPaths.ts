import { useQuery } from '@tanstack/react-query';
import { useMemo } from 'react';
import { blueprintKinds } from '../blueprints/constants';
import { blueprintCatalogueOptions } from '../blueprints/queryOptions';
import { lexiconText } from '../lexicon/lexicon';
import { attributeCardinalities } from '../records/constants';
import { attributeLabel } from '../records/recordDisplay';
import { fieldKinds, type FieldKind } from './constants';
import { parseVisualBlueprint, type VisualAttribute } from './visualModel';

/** A record blueprint of the workspace, as the visual editor reads it. */
export type CatalogueBlueprint = {
  code: string;
  name: string;
  attributes: VisualAttribute[];
};

/** The workspace's record blueprints by code, read from their definitions. */
export const useCatalogueBlueprints = (): ReadonlyMap<
  string,
  CatalogueBlueprint
> => {
  const catalogue = useQuery(blueprintCatalogueOptions());
  return useMemo(
    () =>
      new Map(
        (catalogue.data ?? [])
          .filter(({ kind }) => kind === blueprintKinds.record)
          .map(({ code, definition, name }) => {
            const parsed = parseVisualBlueprint(definition);
            return [
              code,
              {
                attributes:
                  'blueprint' in parsed ? parsed.blueprint.attributes : [],
                code,
                name: lexiconText(name),
              },
            ] as const;
          }),
      ),
    [catalogue.data],
  );
};

/** An attribute or a path through relationships that a view can name. */
export type FieldPathOption = { path: string; label: string };

/** Separates the hops of a path, as in `category.name`. */
export const pathSeparator = '.';
/** Separates the hops of a path's label, as in "Category → Name". */
const labelSeparator = ' → ';

/** Kinds a table cell cannot show: a value only YAML sets up. */
const hiddenColumnKinds: ReadonlySet<FieldKind> = new Set([
  fieldKinds.ownedRecords,
  fieldKinds.other,
]);

const isSingleLink = (attribute: VisualAttribute) =>
  attribute.kind === fieldKinds.link &&
  attribute.targets.length === 1 &&
  (attribute.cardinality ?? attributeCardinalities.one) ===
    attributeCardinalities.one;

/**
 * Columns an Explorer table can show: the blueprint's attributes, then each
 * attribute of the records a relationship links to.
 */
export const columnPathOptions = (
  attributes: readonly VisualAttribute[],
  catalogue: ReadonlyMap<string, CatalogueBlueprint>,
): FieldPathOption[] => {
  const local = attributes.filter(({ kind }) => !hiddenColumnKinds.has(kind));
  const linked = local
    .filter(({ kind }) => kind === fieldKinds.link)
    .flatMap((link) => {
      const seen = new Set<string>();
      return link.targets.flatMap((target) =>
        (catalogue.get(target)?.attributes ?? [])
          .filter(
            ({ code, kind }) =>
              !hiddenColumnKinds.has(kind) &&
              kind !== fieldKinds.link &&
              !seen.has(code) &&
              Boolean(seen.add(code)),
          )
          .map((attribute) => ({
            label: `${attributeLabel(link)}${labelSeparator}${attributeLabel(attribute)}`,
            path: `${link.code}${pathSeparator}${attribute.code}`,
          })),
      );
    });
  return [
    ...local.map((attribute) => ({
      label: attributeLabel(attribute),
      path: attribute.code,
    })),
    ...linked,
  ];
};

/**
 * Relationships the Explorer can browse by: the blueprint's own with a
 * single target blueprint, and one more such hop through each of them.
 */
export const browsePathOptions = (
  attributes: readonly VisualAttribute[],
  catalogue: ReadonlyMap<string, CatalogueBlueprint>,
): FieldPathOption[] =>
  attributes
    .filter(
      (attribute) =>
        attribute.kind === fieldKinds.link && attribute.targets.length === 1,
    )
    .flatMap((link) => [
      { label: attributeLabel(link), path: link.code },
      ...(isSingleLink(link)
        ? (catalogue.get(link.targets[0])?.attributes ?? [])
            .filter(isSingleLink)
            .map((next) => ({
              label: `${attributeLabel(link)}${labelSeparator}${attributeLabel(next)}`,
              path: `${link.code}${pathSeparator}${next.code}`,
            }))
        : []),
    ]);

/** A path's label among `options`, or the path itself. */
export const pathLabel = (options: readonly FieldPathOption[], path: string) =>
  options.find((option) => option.path === path)?.label ?? path;

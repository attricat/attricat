import { useQueries } from '@tanstack/react-query';
import { relationshipPathSeparator } from '../explorer/constants';
import type { SuffixValues } from '../views/suffixes';
import { defaultValuesOptions } from './queryOptions';
import { relationshipIdsForField } from './relationshipFormValues';

type Fields = Readonly<Record<string, string>>;

/** The relationship a suffix path starts with, or `undefined` for a local one. */
const firstHop = (path: string) =>
  path.includes(relationshipPathSeparator)
    ? path.slice(0, path.indexOf(relationshipPathSeparator))
    : undefined;

/**
 * The suffix values a record shows while it is edited, for `paths` such as
 * its layout's (`layoutSuffixPaths`) or a table's columns': the saved
 * record's values, with a local path's value as the user types it, and the
 * paths through a relationship the user changed read from its new target
 * before anything is saved. Saving reads the same paths on the server.
 */
export const useSuffixValues = ({
  blueprint,
  paths,
  contextId,
  saved = {},
  savedFields = {},
  fields,
}: {
  /** The blueprint revision the form edits; nothing is read while unknown. */
  blueprint: { id: string; version: number } | undefined;
  /** The suffix paths shown, each read from the record or its relationships. */
  paths: readonly string[];
  contextId: string | null;
  /** The saved record's suffix values in this context. */
  saved?: SuffixValues;
  /** The saved record's field values, to tell which ones the user changed. */
  savedFields?: Fields;
  /** The form's current field values. */
  fields: Fields;
}): SuffixValues => {
  const changed = [
    ...new Set(
      paths.flatMap((path) => {
        const relationship = firstHop(path);
        return relationship !== undefined &&
          (fields[relationship] ?? '') !== (savedFields[relationship] ?? '')
          ? [relationship]
          : [];
      }),
    ),
  ];
  const previews = useQueries({
    queries: changed.map((relationship) => {
      const [target, ...others] = relationshipIdsForField(
        fields[relationship] ?? '',
      );
      return {
        ...defaultValuesOptions({
          blueprintId: blueprint?.id ?? '',
          blueprintVersion: blueprint?.version ?? 0,
          contextId,
          relationship,
          targetRecordId: target ?? '',
        }),
        // A suffix path follows a single link.
        enabled:
          blueprint !== undefined &&
          target !== undefined &&
          others.length === 0,
      };
    }),
  });
  const values: Record<string, unknown> = { ...saved };
  for (const path of paths) {
    if (firstHop(path) === undefined && path in fields)
      values[path] = fields[path];
  }
  changed.forEach((relationship, index) => {
    // The old target's values stop applying at once, not when the new
    // target's arrive.
    for (const path of paths)
      if (firstHop(path) === relationship) delete values[path];
    Object.assign(values, previews[index]?.data?.suffix_values);
  });
  return values;
};

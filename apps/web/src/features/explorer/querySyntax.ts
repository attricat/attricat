// Explorer query syntax; see apps/docs/src/content/docs/guides/search-syntax.md.
// Kept apart from the parser in `queryLanguage.ts`, which only the Explorer
// page needs, so route search validation can build queries at start-up.
export const querySelectorSeparator = ':';
export const queryWildcard = '*';
/** A selector may name at most three relationships and a scalar leaf. */
export const maximumQueryRelationshipHops = 3;
/** Path leaf matching records by ID: `@id:id-1,id-2` or `rel.@id:id-1`. */
export const queryIdSelector = '@id';
export const queryIdSeparator = ',';

/** Query matching exactly the given records, e.g. `@id:id-1,id-2`. */
export const recordIdsQuery = (ids: string[]) =>
  `${queryIdSelector}${querySelectorSeparator}${ids.join(queryIdSeparator)}`;

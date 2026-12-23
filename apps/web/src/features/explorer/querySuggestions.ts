import type { Attribute } from '../records/api';
import { attributeLabel } from '../records/recordDisplay';
import { attributeValueTypes } from '../records/valueTypes';
import { relationshipPathSeparator } from './constants';
import {
  findAttribute,
  isSearchableLeaf,
  queryCursorContext,
  resolveRelationshipPath,
  schemaFrontier,
  type QueryCursorContext,
  type QuerySchema,
} from './queryLanguage';
import {
  maximumQueryRelationshipHops,
  queryIdSelector,
  querySelectorSeparator,
  queryWildcard,
} from './querySyntax';
import { allowedTargetBlueprints } from '../records/relationshipTargets';

/** Keeps the dropdown scannable; typing narrows longer lists. */
const maximumQuerySuggestions = 50;

const booleanValues = ['true', 'false'];

type LabelledSuggestion = {
  code: string;
  insert: string;
  attribute: Attribute;
  /**
   * Where the typed label starts, when it began in earlier words of the
   * query: `product na` for "Product name".
   */
  replaceStart?: number;
};

export type QuerySuggestion =
  | (LabelledSuggestion & { kind: 'attribute' })
  | (LabelledSuggestion & {
      kind: 'relationship';
      /** Display name of the linked blueprint, or its code. */
      target: string;
    })
  | {
      /** Searches every field of the related record: `relationship:term`. */
      kind: 'allFields';
      code: string;
      insert: string;
      target: string;
    }
  | { kind: 'global'; code: string; insert: string }
  /** Matches listed record IDs: `@id:id-1,id-2`. */
  | { kind: 'ids'; code: string; insert: string }
  | { kind: 'value'; code: string; insert: string };

type QuerySuggestionResult = {
  context: QueryCursorContext;
  suggestions: QuerySuggestion[];
  /** Relationship targets are still loading for this context. */
  loading: boolean;
  /** The value type of the field a value is being typed for, once known. */
  valueType?: string;
};

/** How well a suggestion matches the typed text; lower sorts first. */
const matchRank = { exact: 0, prefix: 1, substring: 2 } as const;
type MatchRank = (typeof matchRank)[keyof typeof matchRank];

const rank = (text: string, partial: string): MatchRank | undefined => {
  const candidate = text.toLowerCase();
  const typed = partial.toLowerCase();
  if (!typed) return matchRank.prefix;
  if (candidate.startsWith(typed))
    return candidate === typed ? matchRank.exact : matchRank.prefix;
  return candidate.includes(typed) ? matchRank.substring : undefined;
};

const byRank = <T extends { code: string }>(
  items: T[],
  rankOf: (item: T) => MatchRank | undefined,
) =>
  items
    .map((item) => ({ item, rank: rankOf(item) }))
    .filter(
      (entry): entry is { item: T; rank: MatchRank } =>
        entry.rank !== undefined,
    )
    .sort((left, right) => left.rank - right.rank)
    .map((entry) => entry.item);

/** Ranks a field by its code or its label, whichever matches better. */
const suggestionRank = (suggestion: QuerySuggestion, partial: string) => {
  if (!('attribute' in suggestion)) return rank(suggestion.code, partial);
  // Several typed words match the label, a stronger signal than one word.
  if (suggestion.replaceStart !== undefined) return matchRank.exact;
  const ranks = [
    rank(suggestion.code, partial),
    rank(attributeLabel(suggestion.attribute), partial),
  ].filter((value) => value !== undefined);
  return ranks.length > 0 ? (Math.min(...ranks) as MatchRank) : undefined;
};

type TypedPhrase = { text: string; start: number };

/**
 * The text being typed joined with the plain words before it, longest first.
 * Labels can contain spaces, but a space also separates search terms, so the
 * words of a label are recognized only by comparing them with the labels.
 */
const typedPhrases = (
  query: string,
  context: Extract<QueryCursorContext, { kind: 'field' }>,
): TypedPhrase[] => {
  if (context.path.length > 0 || !context.partial) return [];
  const words = [...query.slice(0, context.replaceStart).matchAll(/\S+/g)];
  const plain = words.slice(
    words
      .map(([word]) => word.includes(querySelectorSeparator))
      .lastIndexOf(true) + 1,
  );
  return plain.map((word, index) => ({
    text: [...plain.slice(index).map(([text]) => text), context.partial]
      .join(' ')
      .toLowerCase(),
    start: word.index,
  }));
};

const labelStart = (attribute: Attribute, phrases: TypedPhrase[]) => {
  if (phrases.length === 0) return undefined;
  const label = attributeLabel(attribute).toLowerCase();
  return phrases.find((phrase) => label.startsWith(phrase.text))?.start;
};

const targetName = (
  code: string,
  blueprintNames: Map<string, string>,
): string => blueprintNames.get(code) ?? code;

const fieldSuggestions = (
  schema: QuerySchema,
  context: Extract<QueryCursorContext, { kind: 'field' }>,
  phrases: TypedPhrase[],
  blueprintNames: Map<string, string>,
): Omit<QuerySuggestionResult, 'context'> => {
  const depth = context.path.length;
  const resolved = resolveRelationshipPath(schema, context.path);
  if (resolved.status !== 'ok') {
    return { suggestions: [], loading: resolved.status === 'pending' };
  }
  const nested = depth > 0;
  const allowRelationships = depth < maximumQueryRelationshipHops;
  const prefix = context.path.map((part) => part + relationshipPathSeparator);
  const typedPath = prefix.join('');
  const suggestions: QuerySuggestion[] = [];
  if (depth === 1 && resolved.targetCodes.length > 0 && !context.partial) {
    // `rel.` drills into a relationship; offer searching all of its fields
    // until the user starts typing a field name.
    suggestions.push({
      kind: 'allFields',
      code: context.path[0],
      insert: context.path[0] + querySelectorSeparator,
      target: resolved.targetCodes
        .map((code) => targetName(code, blueprintNames))
        .join(', '),
    });
  }
  if (!nested) {
    suggestions.push({
      kind: 'global',
      code: queryWildcard,
      insert: queryWildcard + querySelectorSeparator,
    });
  }
  for (const attribute of resolved.attributes) {
    if (attribute.value_type === attributeValueTypes.relationship) {
      const targets = allowedTargetBlueprints(attribute);
      // A relationship its blueprints declare differently leads nowhere.
      if (
        !allowRelationships ||
        targets.length === 0 ||
        resolved.conflicts.has(attribute.code.toLowerCase())
      )
        continue;
      suggestions.push({
        kind: 'relationship',
        code: attribute.code,
        insert: attribute.code + relationshipPathSeparator,
        attribute,
        replaceStart: labelStart(attribute, phrases),
        target: targets
          .map((code) => targetName(code, blueprintNames))
          .join(', '),
      });
    } else if (
      attribute.value_type !== attributeValueTypes.file &&
      (!nested || isSearchableLeaf(attribute))
    ) {
      suggestions.push({
        kind: 'attribute',
        code: attribute.code,
        insert: attribute.code + querySelectorSeparator,
        attribute,
        replaceStart: labelStart(attribute, phrases),
      });
    }
  }
  suggestions.push({
    kind: 'ids',
    code: queryIdSelector,
    insert: queryIdSelector + querySelectorSeparator,
  });
  // The "all fields" row keeps its place: it matches the path, not `partial`.
  const [first, ...rest] = suggestions;
  const rankOf = (suggestion: QuerySuggestion) =>
    suggestionRank(suggestion, context.partial);
  const ranked =
    first?.kind === 'allFields'
      ? [first, ...byRank(rest, rankOf)]
      : byRank(suggestions, rankOf);
  return {
    suggestions: ranked
      .slice(0, maximumQuerySuggestions)
      .map((suggestion) =>
        suggestion.kind === 'allFields'
          ? suggestion
          : { ...suggestion, code: typedPath + suggestion.code },
      ),
    loading: false,
  };
};

const selectorAttribute = (schema: QuerySchema, selector: string) => {
  const parts = selector.split(relationshipPathSeparator);
  const path = resolveRelationshipPath(schema, parts.slice(0, -1));
  if (path.status !== 'ok') return undefined;
  return findAttribute(path.attributes, parts[parts.length - 1], () => true);
};

const valueSuggestions = (
  attribute: Attribute | undefined,
  context: Extract<QueryCursorContext, { kind: 'value' }>,
): QuerySuggestion[] => {
  if (attribute?.value_type !== attributeValueTypes.boolean) return [];
  return byRank(
    booleanValues.map((value) => ({
      kind: 'value' as const,
      code: value,
      insert: `${value} `,
    })),
    (value) => rank(value.code, context.partial),
  ).filter((suggestion) => suggestion.code !== context.partial);
};

export const querySuggestions = (
  schema: QuerySchema,
  query: string,
  cursor: number,
  blueprintNames: Map<string, string>,
): QuerySuggestionResult => {
  const context = queryCursorContext(query, cursor);
  if (context.kind === 'value') {
    const attribute = selectorAttribute(schema, context.selector);
    return {
      context,
      suggestions: valueSuggestions(attribute, context),
      loading: false,
      valueType: attribute?.value_type,
    };
  }
  return {
    context,
    ...fieldSuggestions(
      schema,
      context,
      typedPhrases(query, context),
      blueprintNames,
    ),
  };
};

/** Inserts a suggestion, returning the new query and caret position. */
export const applyQuerySuggestion = (
  query: string,
  context: QueryCursorContext,
  suggestion: QuerySuggestion,
) => {
  const start =
    suggestion.kind === 'allFields'
      ? // Replace `rel.partial` with `rel:`.
        context.replaceStart - suggestion.code.length - 1
      : (('attribute' in suggestion ? suggestion.replaceStart : undefined) ??
        context.replaceStart);
  let end = context.replaceEnd;
  const last = suggestion.insert.at(-1);
  // Do not duplicate a separator that already follows the replaced text.
  if (
    (last === relationshipPathSeparator || last === querySelectorSeparator) &&
    query[end] === last
  ) {
    end += 1;
  }
  const next = query.slice(0, start) + suggestion.insert + query.slice(end);
  return { query: next, cursor: start + suggestion.insert.length };
};

/** Relationship target blueprints the schema needs to resolve `query`. */
export const queryTargetCodes = (
  schema: QuerySchema,
  query: string,
): string[] => {
  const codes = new Set<string>();
  const add = (path: string[]) => {
    let attributes: Attribute[] | undefined = schema.attributes;
    for (const name of path) {
      if (!attributes) return;
      const relationship = findAttribute(
        attributes,
        name,
        (attribute) =>
          attribute.value_type === attributeValueTypes.relationship,
      );
      const targets = relationship ? allowedTargetBlueprints(relationship) : [];
      for (const code of targets) codes.add(code);
      // A hop is followed further once every blueprint it links to loaded.
      attributes =
        targets.length > 0
          ? schemaFrontier(schema, targets)?.attributes
          : undefined;
    }
  };
  for (const term of query.split(/\s+/)) {
    const separator = term.indexOf(querySelectorSeparator);
    const selector = separator < 0 ? term : term.slice(0, separator);
    // The last part is a leaf (or still being typed), never a hop to load.
    add(selector.split(relationshipPathSeparator).slice(0, -1));
  }
  return [...codes];
};

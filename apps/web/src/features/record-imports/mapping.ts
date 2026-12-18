import { DEFAULT_CONTEXT_CODE } from './constants';
import type {
  RecordImport,
  RecordImportAttributeOption,
  RecordImportColumn,
  RecordImportMapping,
  RecordImportOptions,
} from './schemas';

/** One file column's choice: no attribute leaves the column out. */
export type ColumnChoice = Omit<RecordImportColumn, 'column'>;

/** The choices of every file column, by column index. */
export type MappingDraft = {
  columns: Record<number, ColumnChoice | undefined>;
  updateKey: string | null;
};

/** The draft a page starts from: the last preview's mapping, else the suggestion. */
export const initialDraft = (recordImport: RecordImport): MappingDraft => {
  const mapping = recordImport.mapping ?? recordImport.suggested_mapping;
  return {
    columns: Object.fromEntries(
      (mapping?.columns ?? []).map(({ column, ...choice }) => [column, choice]),
    ),
    updateKey: mapping?.update_key ?? null,
  };
};

/** The choice when a column is set to `attribute`, in the default context. */
export const choiceFor = (
  attribute: RecordImportAttributeOption,
): ColumnChoice => ({
  attribute_code: attribute.code,
  context_code: null,
  relationship_match: attribute.relationship_matches[0] ?? null,
});

const contextOf = (choice: ColumnChoice) =>
  choice.context_code ?? DEFAULT_CONTEXT_CODE;

/** The draft as the API takes it. */
export const draftMapping = (draft: MappingDraft): RecordImportMapping => ({
  columns: Object.entries(draft.columns).flatMap(([column, choice]) =>
    choice
      ? [
          {
            column: Number(column),
            attribute_code: choice.attribute_code,
            context_code:
              contextOf(choice) === DEFAULT_CONTEXT_CODE
                ? null
                : choice.context_code,
            relationship_match: choice.relationship_match ?? null,
          },
        ]
      : [],
  ),
  update_key: draft.updateKey,
});

/** Columns that fill the same attribute in the same context as an earlier one. */
export const repeatedColumns = (draft: MappingDraft) => {
  const seen = new Set<string>();
  const repeated = new Set<number>();
  for (const [column, choice] of Object.entries(draft.columns)) {
    if (!choice) continue;
    const target = `${choice.attribute_code}\u0000${contextOf(choice)}`;
    if (seen.has(target)) repeated.add(Number(column));
    seen.add(target);
  }
  return repeated;
};

/**
 * Attributes of the update key that no column fills in the default
 * context; rows cannot be matched to records without them.
 */
export const missingKeyAttributes = (
  draft: MappingDraft,
  options: RecordImportOptions,
) => {
  const key = options.unique_keys.find((item) => item.code === draft.updateKey);
  if (!key) return [];
  const mapped = new Set(
    Object.values(draft.columns).flatMap((choice) =>
      choice && contextOf(choice) === DEFAULT_CONTEXT_CODE
        ? [choice.attribute_code]
        : [],
    ),
  );
  return key.attributes.filter((code) => !mapped.has(code));
};

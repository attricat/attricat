export const optionKinds = {
  record: 'record',
  create: 'create',
  browse: 'browse',
  scope: 'scope',
} as const;

export type RecordOption = {
  kind: typeof optionKinds.record;
  id: string;
  label: string;
  blueprint?: string;
  isSample?: boolean;
};
export type ActionOption =
  | { kind: typeof optionKinds.create; query: string }
  | { kind: typeof optionKinds.browse };
/** A blueprint to search, the first of the two steps over many targets. */
export type ScopeOption = {
  kind: typeof optionKinds.scope;
  blueprint: string;
};
export type RelationshipOption = RecordOption | ActionOption | ScopeOption;

export const isRecordOption = (
  option: RelationshipOption,
): option is RecordOption => option.kind === optionKinds.record;

export const isScopeOption = (
  option: RelationshipOption,
): option is ScopeOption => option.kind === optionKinds.scope;

export const relationshipOptionKey = (option: RelationshipOption) => {
  if (isRecordOption(option)) return option.id;
  return isScopeOption(option)
    ? `${option.kind}:${option.blueprint}`
    : option.kind;
};

/** The blueprints whose name contains the typed text, in any case. */
export const scopeOptions = (
  targets: readonly string[],
  blueprintName: (code: string) => string,
  text: string,
): ScopeOption[] =>
  targets
    .filter((code) =>
      blueprintName(code)
        .toLocaleLowerCase()
        .includes(text.toLocaleLowerCase()),
    )
    .map((blueprint) => ({ kind: optionKinds.scope, blueprint }));

/**
 * Browsing first, so it stays in place while matches load, then the matching
 * records, then creating one, for when none of them fits.
 */
export const recordAndActionOptions = ({
  canBrowse,
  canCreate,
  matches,
  text,
}: {
  canBrowse: boolean;
  canCreate: boolean;
  matches: readonly Omit<RecordOption, 'kind'>[];
  text: string;
}): (RecordOption | ActionOption)[] => [
  ...(canBrowse ? [{ kind: optionKinds.browse }] : []),
  ...matches.map((match) => ({ kind: optionKinds.record, ...match })),
  // A record is created from the typed text, so there must be some.
  ...(canCreate && text ? [{ kind: optionKinds.create, query: text }] : []),
];

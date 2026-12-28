import { isJsonObject } from '../../api/jsonObject';
import type { Rule } from '../rules/schemas';
import type { Attribute } from './api';
import { attributeLabel } from './recordDisplay';
import {
  statusConfiguration,
  statusCovers,
  statusCodeLabel,
  statusOptionLabel,
} from './status';
import {
  recordSchemaChecksKeyword,
  relationshipPredicateTypes,
} from './constants';

/** How a blueprint ties an attribute to others. */
export const attributeConnectionKinds = {
  required: 'required',
  schemaCondition: 'schema_condition',
  check: 'check',
  transitionCondition: 'transition_condition',
  statusLock: 'status_lock',
  uniqueKey: 'unique_key',
  rule: 'rule',
  dropdownLabel: 'dropdown_label',
  include: 'include',
} as const;
type AttributeConnectionKind =
  (typeof attributeConnectionKinds)[keyof typeof attributeConnectionKinds];

export type AttributeConnection = {
  kind: AttributeConnectionKind;
  /** Every attribute the connection involves; each of them shows it. */
  attributeCodes: readonly string[];
  /**
   * The attributes the connection starts from, when it has a direction: a
   * status that locks others, or a schema condition's `if` side.
   */
  sources?: readonly string[];
  /** The check, key, rule, mixin or status attribute behind it. */
  name?: string;
  /** The mixin version an included attribute comes from. */
  version?: number;
  /** Status options or the mixin attribute selected. */
  detail?: string;
  /** A transition's status labels; a missing side is no status. */
  transition?: { from?: string; to?: string };
};

type JsonObject = Record<string, unknown>;

/** The strings of a list; nothing for any other value. */
export const strings = (value: unknown) =>
  Array.isArray(value)
    ? value.filter((item): item is string => typeof item === 'string')
    : [];
/** The objects of a list; nothing for any other value. */
export const objects = (value: unknown) =>
  Array.isArray(value) ? value.filter(isJsonObject) : [];
export const unique = (codes: readonly string[]) => [...new Set(codes)];

/**
 * Codes of this record's attributes that a predicate reads. Inside `linked`
 * and `referenced_by`, `attribute_code` names an attribute of the other
 * record and `subject_attribute_code` one of this record.
 */
export const predicateAttributeCodes = (
  predicate: unknown,
  linked = false,
): string[] => {
  if (!isJsonObject(predicate)) return [];
  const own = linked
    ? [predicate.subject_attribute_code]
    : [
        predicate.attribute_code,
        predicate.other_attribute_code,
        ...strings(predicate.attribute_codes),
      ];
  // `referenced_by` names a relationship of the referencing blueprint.
  const relationship =
    predicate.type === relationshipPredicateTypes.linked ||
    predicate.type === relationshipPredicateTypes.acyclic
      ? [predicate.relationship_code]
      : [];
  const nestedLinked =
    linked ||
    predicate.type === relationshipPredicateTypes.linked ||
    predicate.type === relationshipPredicateTypes.referencedBy;
  const nested = [
    predicate.predicate,
    ...(Array.isArray(predicate.predicates) ? predicate.predicates : []),
  ].flatMap((item) => predicateAttributeCodes(item, nestedLinked));
  return unique(
    [...own, ...relationship, ...nested].filter(
      (code): code is string => typeof code === 'string',
    ),
  );
};

/** Attributes a JSON Schema part constrains at the record's root. */
const schemaAttributeCodes = (schema: unknown) =>
  isJsonObject(schema)
    ? unique([
        ...(isJsonObject(schema.properties)
          ? Object.keys(schema.properties)
          : []),
        ...strings(schema.required),
      ])
    : [];

const schemaCondition = (
  sources: readonly string[],
  targets: readonly string[],
): AttributeConnection[] =>
  sources.length > 0 && targets.length > 0
    ? [
        {
          kind: attributeConnectionKinds.schemaCondition,
          attributeCodes: unique([...sources, ...targets]),
          sources,
        },
      ]
    : [];

/** `if`/`then`/`else` at the root and in its root compositions. */
const conditionalSchemas = (schema: JsonObject): AttributeConnection[] => [
  ...('if' in schema
    ? schemaCondition(
        schemaAttributeCodes(schema.if),
        unique([
          ...schemaAttributeCodes(schema.then),
          ...schemaAttributeCodes(schema.else),
        ]),
      )
    : []),
  ...['allOf', 'anyOf', 'oneOf'].flatMap((keyword) =>
    objects(schema[keyword]).flatMap(conditionalSchemas),
  ),
];

const recordSchemaConnections = (
  recordSchema: unknown,
): AttributeConnection[] => {
  if (!isJsonObject(recordSchema)) return [];
  const dependentRequired = isJsonObject(recordSchema.dependentRequired)
    ? recordSchema.dependentRequired
    : {};
  const dependentSchemas = isJsonObject(recordSchema.dependentSchemas)
    ? recordSchema.dependentSchemas
    : {};
  const checks = objects(recordSchema[recordSchemaChecksKeyword]);
  return [
    ...strings(recordSchema.required).map((code) => ({
      kind: attributeConnectionKinds.required,
      attributeCodes: [code],
    })),
    ...Object.entries(dependentRequired).flatMap(([source, targets]) =>
      schemaCondition([source], strings(targets)),
    ),
    ...Object.entries(dependentSchemas).flatMap(([source, schema]) =>
      schemaCondition([source], schemaAttributeCodes(schema)),
    ),
    ...conditionalSchemas(recordSchema),
    ...checks.flatMap((check) => {
      const codes = predicateAttributeCodes(check.predicate);
      const name =
        typeof check.message === 'string' ? check.message : check.code;
      return codes.length > 0 && typeof name === 'string'
        ? [
            {
              kind: attributeConnectionKinds.check,
              attributeCodes: codes,
              name,
            },
          ]
        : [];
    }),
  ];
};

const statusConnections = (
  attributes: readonly Attribute[],
): AttributeConnection[] =>
  attributes.flatMap((status) => {
    const config = statusConfiguration(status);
    if (!config) return [];
    const name = attributeLabel(status);
    // One connection for the attributes locked in the same options.
    const lockingOptions = new Map<string, string[]>();
    for (const attribute of attributes) {
      const options = config.options
        .filter(
          (option) =>
            option.lock &&
            statusCovers(option.lock, attribute.code, status.code),
        )
        .map(statusOptionLabel);
      if (options.length === 0) continue;
      const detail = options.join(', ');
      lockingOptions.set(detail, [
        ...(lockingOptions.get(detail) ?? []),
        attribute.code,
      ]);
    }
    const locks = [...lockingOptions].map(([detail, codes]) => ({
      kind: attributeConnectionKinds.statusLock,
      attributeCodes: [status.code, ...codes],
      sources: [status.code],
      name,
      detail,
    }));
    const conditions = (config.transitions ?? []).flatMap((transition) => {
      const codes = unique(
        (transition.conditions ?? []).flatMap((condition) =>
          predicateAttributeCodes(condition.predicate),
        ),
      ).filter((code) => code !== status.code);
      if (codes.length === 0) return [];
      const from =
        transition.from === null
          ? undefined
          : statusCodeLabel(config, transition.from);
      const to =
        transition.to === null
          ? undefined
          : statusCodeLabel(config, transition.to);
      return [
        {
          kind: attributeConnectionKinds.transitionCondition,
          attributeCodes: [status.code, ...codes],
          sources: [status.code],
          name,
          transition: { from, to },
        },
      ];
    });
    return [...locks, ...conditions];
  });

const ruleConnections = (rules: readonly Rule[]): AttributeConnection[] =>
  rules.flatMap((rule) => {
    const plan = isJsonObject(rule.compiled_plan) ? rule.compiled_plan : {};
    const enforcement = isJsonObject(plan.enforcement) ? plan.enforcement : {};
    const transitions = objects(enforcement.transitions);
    const codes = unique([
      ...predicateAttributeCodes(plan.predicate),
      ...transitions.flatMap((transition) =>
        strings([transition.attribute_code]),
      ),
    ]);
    return codes.length > 0
      ? [
          {
            kind: attributeConnectionKinds.rule,
            attributeCodes: codes,
            name: rule.name,
          },
        ]
      : [];
  });

/**
 * What a blueprint's attributes and record schema, and the rules enabled for
 * it, tie attributes to. `definitionConnections` reads the parts that only the
 * definition source records.
 */
export const blueprintConnections = ({
  attributes,
  recordSchema,
  rules = [],
}: {
  attributes: readonly Attribute[];
  recordSchema: unknown;
  rules?: readonly Rule[];
}): AttributeConnection[] => [
  ...recordSchemaConnections(recordSchema),
  ...statusConnections(attributes),
  ...ruleConnections(rules),
];

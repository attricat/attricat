import { isJsonObject } from '../../api/jsonObject';
import { parseStrictYaml } from '../../components/yamlSyntax';
import { relationshipPathSeparator } from '../explorer/constants';
import {
  attributeConnectionKinds,
  objects,
  strings,
  unique,
  type AttributeConnection,
} from './attributeConnections';

/** Parts that only the blueprint's definition source records. */
export const definitionConnections = (
  definition: string,
): AttributeConnection[] => {
  const parsed = parseStrictYaml(definition);
  if ('error' in parsed || !isJsonObject(parsed.data)) return [];
  const source = parsed.data;
  const includes = new Map(
    objects(source.includes).map((include) => [include.alias, include]),
  );
  const views = isJsonObject(source.views) ? source.views : {};
  // A path such as `product.name` connects the label to its relationship.
  const dropdown = isJsonObject(views.dropdown_option)
    ? unique(
        strings(views.dropdown_option.fields).map(
          (field) => field.split(relationshipPathSeparator)[0],
        ),
      )
    : [];
  return [
    ...objects(source.unique_keys).flatMap((key) => {
      const codes = strings(key.attributes);
      return codes.length > 0 && typeof key.code === 'string'
        ? [
            {
              kind: attributeConnectionKinds.uniqueKey,
              attributeCodes: codes,
              name: key.code,
            },
          ]
        : [];
    }),
    ...(dropdown.length > 0
      ? [
          {
            kind: attributeConnectionKinds.dropdownLabel,
            attributeCodes: dropdown,
          },
        ]
      : []),
    ...objects(source.attributes).flatMap((attribute) => {
      if (
        typeof attribute.code !== 'string' ||
        typeof attribute.from !== 'string'
      )
        return [];
      const include = includes.get(attribute.from.split('.')[0]);
      return [
        {
          kind: attributeConnectionKinds.include,
          attributeCodes: [attribute.code],
          ...(include && typeof include.code === 'string'
            ? {
                name: include.code,
                ...(typeof include.version === 'number' && {
                  version: include.version,
                }),
              }
            : { name: attribute.from }),
          detail: attribute.from,
        },
      ];
    }),
  ];
};

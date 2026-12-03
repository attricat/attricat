import type { YamlOutline } from '../../components/yamlOutline';
import { aliasKey, includesKey } from './constants';

/** Each include that names an alias, with its position in `includes`. */
export const includeAliases = (outline: YamlOutline) =>
  outline.entries.flatMap(({ path, value }) =>
    path.length === 3 &&
    path[0] === includesKey &&
    path[2] === aliasKey &&
    typeof value === 'string'
      ? [{ alias: value, index: path[1] }]
      : [],
  );

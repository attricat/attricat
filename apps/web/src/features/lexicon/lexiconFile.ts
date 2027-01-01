import { YAML_FILE_EXTENSIONS } from './constants';
import { lexiconFileSchema, type LexiconFile } from './schemas';
import { downloadUrl } from '../../components/downloadUrl';
import { formatJson } from '../../components/jsonTokens';

/** Throws on invalid YAML, as `JSON.parse` does on invalid JSON. */
const parseYaml = async (source: string) => {
  // Only a YAML import needs the parser; the page opens without it.
  const { parseStrictYaml } = await import('../../components/yamlSyntax');
  const parsed = parseStrictYaml(source);
  if ('error' in parsed) throw new SyntaxError();
  return parsed.data;
};

/** Reads an import file as JSON, or as YAML when its name ends in `.yaml` or `.yml`. */
export const parseLexiconFile = async (
  name: string,
  source: string,
): Promise<LexiconFile> =>
  lexiconFileSchema.parse(
    YAML_FILE_EXTENSIONS.some((extension) =>
      name.toLowerCase().endsWith(extension),
    )
      ? await parseYaml(source)
      : JSON.parse(source),
  );

/** Saves an export as `lexicon-<language>.json`. */
export const downloadLexiconFile = (file: LexiconFile) => {
  const url = URL.createObjectURL(
    new Blob([`${formatJson(file)}\n`], {
      type: 'application/json',
    }),
  );
  downloadUrl(url, `lexicon-${file.language}.json`);
  URL.revokeObjectURL(url);
};

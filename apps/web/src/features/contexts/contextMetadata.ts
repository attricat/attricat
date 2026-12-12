import { isJsonObject } from '../../api/jsonObject';

type ContextMetadataResult =
  | { data: Record<string, unknown>; errorKey?: never }
  | { data?: never; errorKey: string };

/** Parse context metadata entered as JSON; it must be a JSON object. */
export const parseContextMetadata = (value: string): ContextMetadataResult => {
  let data: unknown;
  try {
    data = JSON.parse(value);
  } catch {
    return { errorKey: 'contexts.invalidMetadataJson' };
  }
  return isJsonObject(data)
    ? { data }
    : { errorKey: 'contexts.metadataMustBeObject' };
};

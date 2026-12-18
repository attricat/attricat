import { useQuery } from '@tanstack/react-query';
import { fileStatuses, UNAVAILABLE_FILE_STATUSES } from './constants';
import { fileMetadataOptions } from './queryOptions';

/**
 * A file's metadata and one of its rendered variants. The variant is
 * unavailable once the file failed, was rejected as infected, was deleted,
 * finished without it, or its metadata could not be loaded; until then it
 * may still be scanned or processed.
 */
export const useFileVariant = (fileId: string, kind: string) => {
  const metadata = useQuery(fileMetadataOptions(fileId));
  const status = metadata.data?.status;
  const variant = metadata.data?.variants.find((item) => item.kind === kind);
  const ready = status === fileStatuses.ready;
  const unavailable =
    metadata.isError ||
    (ready && !variant) ||
    UNAVAILABLE_FILE_STATUSES.has(status ?? '');
  return { metadata, ready, unavailable, variant };
};

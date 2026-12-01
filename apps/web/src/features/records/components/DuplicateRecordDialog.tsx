import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useNavigate } from '@tanstack/react-router';
import { useTranslation } from 'react-i18next';
import {
  duplicateRecord,
  getDuplicatePreview,
  type AttricatRecord,
} from '../api';
import { invalidateRecordSearches } from '../invalidateRecord';
import { recordQueryKeys } from '../queryKeys';
import type { OwnedRecordCount } from '../schemas';
import { ConfirmDialog } from '../../../components/ConfirmDialog';
import { ApiRequestError } from '../../../api/request';
import { DUPLICATE_NEEDS_UNIQUE_VALUES_ERROR_CODE } from '../constants';
import { lexiconText } from '../../lexicon/lexicon';
import { formatList } from '../../../i18n/listFormat';

/**
 * Confirms copying a record, naming the records that are part of it
 * (its `owned_records`, such as an order's lines) which are copied with it,
 * then reports the copy. A record whose copy would lack a required unique
 * value cannot be copied, so the dialog then offers creating another record
 * of its blueprint instead.
 */
export const DuplicateRecordDialog = ({
  blueprint,
  recordId,
  onClose,
  onDuplicated,
}: {
  /** The record's blueprint, offered when the record cannot be copied. */
  blueprint?: { code: string; name: string };
  recordId: string;
  onClose: () => void;
  onDuplicated: (copy: AttricatRecord) => void;
}) => {
  const { t } = useTranslation();
  const client = useQueryClient();
  const navigate = useNavigate();
  const preview = useQuery({
    queryKey: recordQueryKeys.duplicatePreview(recordId),
    queryFn: ({ signal }) => getDuplicatePreview(recordId, signal),
  });
  const duplication = useMutation({
    mutationFn: () => duplicateRecord(recordId),
    onSuccess: (copy) => {
      void invalidateRecordSearches(client);
      onDuplicated(copy);
    },
  });
  const createInstead =
    blueprint &&
    duplication.error instanceof ApiRequestError &&
    duplication.error.code === DUPLICATE_NEEDS_UNIQUE_VALUES_ERROR_CODE;

  return (
    <ConfirmDialog
      confirmLabel={
        createInstead
          ? t('records.createAnother', {
              blueprint: lexiconText(blueprint.name),
            })
          : t('records.duplicateRecord')
      }
      error={duplication.error}
      isPending={duplication.isPending}
      onClose={onClose}
      onConfirm={() => {
        if (!createInstead) {
          duplication.mutate();
          return;
        }
        onClose();
        void navigate({
          search: { blueprint: blueprint.code },
          to: '/records/new',
        });
      }}
      title={t('records.duplicateRecord')}
    >
      {t('records.duplicateRecordConfirmation')}
      <OwnedRecordsNotice owned={preview.data?.owned_records ?? []} />
    </ConfirmDialog>
  );
};

/** Names the owned records a duplicate copies too, with their counts. */
const OwnedRecordsNotice = ({ owned }: { owned: OwnedRecordCount[] }) => {
  const { t } = useTranslation();
  if (owned.length === 0) return null;
  const count = owned.reduce((total, records) => total + records.count, 0);
  const records = formatList(
    owned.map((records) =>
      t('records.duplicateOwnedRecordCount', {
        blueprint: lexiconText(records.blueprint_name),
        number: records.count,
      }),
    ),
  );
  return <> {t('records.duplicateOwnedRecords', { count, records })}</>;
};

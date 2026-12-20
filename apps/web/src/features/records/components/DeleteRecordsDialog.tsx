import { useMutation, useQueryClient } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { ConfirmDialog } from '../../../components/ConfirmDialog';
import { deleteRecords } from '../api';
import { removeRecord } from '../invalidateRecord';

/**
 * Confirms deleting several records at once. The server deletes all of them
 * or none, so a record that cannot be deleted leaves the rest in place and
 * its reason shows in the dialog.
 */
export const DeleteRecordsDialog = ({
  recordIds,
  onClose,
  onDeleted,
}: {
  recordIds: readonly string[];
  onClose: () => void;
  onDeleted: () => void;
}) => {
  const { t } = useTranslation();
  const client = useQueryClient();
  const deletion = useMutation({
    mutationFn: () => deleteRecords(recordIds),
    onSuccess: () => {
      onDeleted();
      for (const id of recordIds) void removeRecord(client, id);
    },
  });
  const count = recordIds.length;

  return (
    <ConfirmDialog
      confirmLabel={t('records.deleteRecords', { count })}
      destructive
      error={deletion.error}
      isPending={deletion.isPending}
      onClose={onClose}
      onConfirm={() => deletion.mutate()}
      title={t('records.deleteRecords', { count })}
    >
      {t('records.deleteRecordsConfirmation', { count })}
    </ConfirmDialog>
  );
};

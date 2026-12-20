import { useMutation } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { DownloadIcon } from 'lucide-react';
import { ActionMenuItem } from '../../components/ActionMenuItem';
import { downloadUrl } from '../../components/downloadUrl';
import { useToast } from '../../components/useToast';
import { errorMessage } from '../../api/errors';
import { useFormatLocale } from '../../numbers/useNumberFormat';
import { exportRecordsCsv, type RecordSearchScope } from '../records/api';
import { csvSeparatorFor } from './csvSeparator';

/** The file extension of an export. */
const CSV_EXTENSION = '.csv';

/**
 * Saves every record the `scope` search finds as a CSV file that an import
 * reads back: the current search, or with `selection` the selected records.
 */
export const ExportRecordsMenuItem = ({
  onDone,
  scope,
  selection = false,
}: {
  onDone: () => void;
  scope: RecordSearchScope;
  /** The scope names selected records, not what a search finds. */
  selection?: boolean;
}) => {
  const { t } = useTranslation();
  const { show } = useToast();
  const locale = useFormatLocale();
  const exportRecords = useMutation({
    // The download is the feedback; a failure shows its own toast.
    meta: { toast: false },
    mutationFn: () => exportRecordsCsv(scope, csvSeparatorFor(locale)),
    onSuccess: (file) => {
      const url = URL.createObjectURL(file);
      downloadUrl(url, `${scope.blueprint}${CSV_EXTENSION}`);
      URL.revokeObjectURL(url);
      onDone();
    },
    onError: (error) =>
      show({ message: errorMessage(error), severity: 'error' }),
  });
  return (
    <ActionMenuItem
      disabled={exportRecords.isPending}
      icon={DownloadIcon}
      onClick={() => exportRecords.mutate()}
      secondary={t(
        selection
          ? 'recordImports.exportSelectionHint'
          : 'recordImports.exportHint',
      )}
    >
      {exportRecords.isPending
        ? t('recordImports.exporting')
        : t('recordImports.export')}
    </ActionMenuItem>
  );
};

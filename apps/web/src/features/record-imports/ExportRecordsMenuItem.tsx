import { useState } from 'react';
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
 * Saves every record the current search finds as a CSV file that an import
 * reads back.
 */
export const ExportRecordsMenuItem = ({
  onDone,
  scope,
}: {
  onDone: () => void;
  scope: RecordSearchScope;
}) => {
  const { t } = useTranslation();
  const { show } = useToast();
  const locale = useFormatLocale();
  const [exporting, setExporting] = useState(false);
  const exportRecords = async () => {
    setExporting(true);
    try {
      const file = await exportRecordsCsv(scope, csvSeparatorFor(locale));
      const url = URL.createObjectURL(file);
      downloadUrl(url, `${scope.blueprint}${CSV_EXTENSION}`);
      URL.revokeObjectURL(url);
      onDone();
    } catch (error) {
      show({ message: errorMessage(error as Error), severity: 'error' });
    } finally {
      setExporting(false);
    }
  };
  return (
    <ActionMenuItem
      disabled={exporting}
      icon={DownloadIcon}
      onClick={() => void exportRecords()}
      secondary={t('recordImports.exportHint')}
    >
      {exporting ? t('recordImports.exporting') : t('recordImports.export')}
    </ActionMenuItem>
  );
};

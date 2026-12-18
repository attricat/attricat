import {
  BanIcon,
  CircleCheckIcon,
  CircleXIcon,
  FileTextIcon,
  SearchCheckIcon,
  LoaderIcon,
} from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { StatusChip, type StatusChipStyle } from '../../components/StatusChip';
import type { RecordImportStatus } from './constants';

const statusChips = {
  uploaded: { color: 'default', icon: FileTextIcon },
  previewing: { color: 'info', icon: LoaderIcon },
  previewed: { color: 'primary', icon: SearchCheckIcon },
  queued: { color: 'info', icon: LoaderIcon },
  running: { color: 'info', icon: LoaderIcon },
  completed: { color: 'success', icon: CircleCheckIcon },
  failed: { color: 'error', icon: CircleXIcon },
  cancelled: { color: 'default', icon: BanIcon },
} as const satisfies Record<RecordImportStatus, StatusChipStyle>;

export const RecordImportStatusChip = ({
  status,
}: {
  status: RecordImportStatus;
}) => {
  const { t } = useTranslation();
  return (
    <StatusChip
      label={t(`recordImports.statuses.${status}`)}
      size="small"
      style={statusChips[status]}
    />
  );
};

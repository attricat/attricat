import { Box, IconButton, Stack, Typography } from '@mui/material';
import {
  CircleCheckIcon,
  CircleXIcon,
  ClockIcon,
  DownloadIcon,
  LoaderIcon,
  ScanSearchIcon,
  ShieldAlertIcon,
  Trash2Icon,
  UploadIcon,
} from 'lucide-react';
import { useId } from 'react';
import { useTranslation } from 'react-i18next';
import { StatusChip, type StatusChipStyle } from '../../components/StatusChip';
import { fileDownloadUrl } from './api';
import { fileStatuses, UPLOADED_FILE_THUMBNAIL_SIZE } from './constants';
import { FileThumbnail } from './FileThumbnail';
import type { FileMetadata } from './schemas';

const statusChips = {
  [fileStatuses.uploading]: { color: 'default', icon: UploadIcon },
  [fileStatuses.scanning]: { color: 'default', icon: ScanSearchIcon },
  [fileStatuses.queued]: { color: 'default', icon: ClockIcon },
  [fileStatuses.processing]: { color: 'default', icon: LoaderIcon },
  [fileStatuses.ready]: { color: 'default', icon: CircleCheckIcon },
  [fileStatuses.failed]: { color: 'default', icon: CircleXIcon },
  [fileStatuses.infected]: { color: 'error', icon: ShieldAlertIcon },
  [fileStatuses.deleted]: { color: 'default', icon: Trash2Icon },
} as const satisfies Record<FileMetadata['status'], StatusChipStyle>;

type Props = {
  file: FileMetadata;
  /** Offers removal; left out where the file cannot change. */
  onRemove?: () => void;
  removeDisabled?: boolean;
  showThumbnail: boolean;
};

/**
 * A stored file with its processing status and download link. A file waiting
 * for its malware scan, or rejected by it, cannot be downloaded.
 */
export const UploadedFileRow = ({
  file,
  onRemove,
  removeDisabled,
  showThumbnail,
}: Props) => {
  const { t } = useTranslation();
  const noticeId = useId();
  const infected = file.status === fileStatuses.infected;
  const held = infected || file.status === fileStatuses.scanning;
  return (
    <Box>
      <Stack direction="row" spacing={1} sx={{ alignItems: 'center' }}>
        {showThumbnail && (
          <FileThumbnail file={file} size={UPLOADED_FILE_THUMBNAIL_SIZE} />
        )}
        <Typography sx={{ flexGrow: 1 }}>{file.filename}</Typography>
        <StatusChip
          label={t(`files.status.${file.status}`)}
          size="small"
          style={statusChips[file.status]}
        />
        <IconButton
          aria-describedby={infected ? noticeId : undefined}
          aria-label={t('files.downloadFile', { filename: file.filename })}
          component="a"
          disabled={held}
          href={held ? undefined : fileDownloadUrl(file.id)}
        >
          <DownloadIcon />
        </IconButton>
        {onRemove && (
          <IconButton
            aria-describedby={infected ? noticeId : undefined}
            aria-label={t('files.removeImage', { filename: file.filename })}
            color="error"
            disabled={removeDisabled}
            onClick={onRemove}
          >
            <Trash2Icon />
          </IconButton>
        )}
      </Stack>
      {infected && (
        <Typography color="error" id={noticeId} variant="body2">
          {t('apiErrors.file_infected')}
        </Typography>
      )}
    </Box>
  );
};

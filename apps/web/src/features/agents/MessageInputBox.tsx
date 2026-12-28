import {
  Chip,
  CircularProgress,
  IconButton,
  Paper,
  Stack,
  TextField,
  Tooltip,
} from '@mui/material';
import { ArrowUpIcon, PaperclipIcon } from 'lucide-react';
import { useRef } from 'react';
import { useTranslation } from 'react-i18next';
import { composerBorderRadius, composerMaxRows } from './constants';
import { progressSizes } from '../../components/iconSizes';
import { isComposing } from '../../components/isComposing';

type MessageInputBoxProps = {
  /** Whether a message may be sent now; typing is still possible. */
  canSend?: boolean;
  /** Replaces the send tooltip when `canSend` needs explaining. */
  cannotSendReason?: string;
  content: string;
  files: File[];
  isPending: boolean;
  minRows: number;
  onContentChange: (content: string) => void;
  onFilesChange: (files: File[]) => void;
  onRemoveFile: (file: File) => void;
  onSubmit: () => void;
};

const attachmentKey = (file: File) =>
  `${file.name}:${file.size}:${file.lastModified}`;

export const MessageInputBox = ({
  canSend = true,
  cannotSendReason,
  content,
  files,
  isPending,
  minRows,
  onContentChange,
  onFilesChange,
  onRemoveFile,
  onSubmit,
}: MessageInputBoxProps) => {
  const { t } = useTranslation();
  const attachmentInput = useRef<HTMLInputElement>(null);
  return (
    <Paper
      elevation={0}
      sx={{
        border: 1,
        borderColor: 'divider',
        borderRadius: composerBorderRadius,
        p: 0.75,
      }}
    >
      <TextField
        fullWidth
        hiddenLabel
        maxRows={composerMaxRows}
        minRows={minRows}
        multiline
        onChange={(event) => onContentChange(event.target.value)}
        onKeyDown={(event) => {
          if (event.key === 'Enter' && !event.shiftKey && !isComposing(event)) {
            event.preventDefault();
            onSubmit();
          }
        }}
        placeholder={t('agents.messagePlaceholder')}
        slotProps={{
          // Read-only while sending: disabling it would drop the focus, and
          // with it the way to type the next message.
          htmlInput: { 'aria-label': t('agents.message'), readOnly: isPending },
        }}
        sx={{ '& .MuiOutlinedInput-notchedOutline': { border: 0 } }}
        value={content}
      />
      <input
        disabled={isPending}
        hidden
        multiple
        onChange={(event) => {
          onFilesChange(Array.from(event.target.files ?? []));
          event.target.value = '';
        }}
        ref={attachmentInput}
        type="file"
      />
      {files.length > 0 && (
        <Stack direction="row" spacing={1} sx={{ flexWrap: 'wrap', px: 1 }}>
          {files.map((file) => (
            <Chip
              key={attachmentKey(file)}
              label={file.name}
              onDelete={isPending ? undefined : () => onRemoveFile(file)}
              size="small"
            />
          ))}
        </Stack>
      )}
      <Stack
        direction="row"
        sx={{
          alignItems: 'center',
          justifyContent: 'space-between',
          mt: 0.5,
        }}
      >
        <Tooltip title={t('agents.addFiles')}>
          <IconButton
            aria-label={t('agents.addFiles')}
            disabled={isPending}
            onClick={() => attachmentInput.current?.click()}
          >
            <PaperclipIcon />
          </IconButton>
        </Tooltip>
        <Tooltip title={cannotSendReason ?? t('agents.send')}>
          <span>
            <IconButton
              aria-label={t('agents.send')}
              color="primary"
              disabled={
                (!content.trim() && files.length === 0) || isPending || !canSend
              }
              type="submit"
            >
              {isPending ? (
                <CircularProgress
                  enableTrackSlot
                  size={progressSizes.standard}
                />
              ) : (
                <ArrowUpIcon />
              )}
            </IconButton>
          </span>
        </Tooltip>
      </Stack>
    </Paper>
  );
};

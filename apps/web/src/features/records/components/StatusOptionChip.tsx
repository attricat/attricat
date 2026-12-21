import { Chip } from '@mui/material';
import { tagColorSwatches } from '../../../app/tagColors';
import { statusColor, type StatusTone } from '../status';

/** A blueprint status, including neutral or retired values. */
export const StatusOptionChip = ({
  label,
  tone,
}: {
  label: string;
  tone?: StatusTone;
}) => {
  const color = statusColor(tone);
  return (
    <Chip
      component="span"
      label={label}
      title={label}
      color={tone}
      size="small"
      variant={color ? 'filled' : 'outlined'}
      sx={
        color
          ? (theme) => {
              const { background, text } =
                tagColorSwatches[theme.palette.mode][color];
              // Override the filled warning chip's on-main text as well.
              return {
                '&.MuiChip-filled': { bgcolor: background, color: text },
              };
            }
          : undefined
      }
    />
  );
};

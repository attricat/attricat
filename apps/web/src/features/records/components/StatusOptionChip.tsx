import { Chip } from '@mui/material';
import { tagColorSwatches } from '../../../app/tagColors';
import { statusColor, isStatusTone, type StatusColor } from '../status';

/** A blueprint option, including neutral or retired statuses. */
export const StatusOptionChip = ({
  label,
  color,
}: {
  label: string;
  color?: StatusColor;
}) => {
  const swatch = statusColor(color);
  return (
    <Chip
      component="span"
      label={label}
      title={label}
      color={isStatusTone(color) ? color : undefined}
      size="small"
      variant={swatch ? 'filled' : 'outlined'}
      sx={
        swatch
          ? (theme) => {
              const { background, text } =
                tagColorSwatches[theme.palette.mode][swatch];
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

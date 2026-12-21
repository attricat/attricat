import { Box, MenuItem, TextField } from '@mui/material';
import { useTranslation } from 'react-i18next';
import { tagColorCodes, type TagColor } from '../../../app/tagColors';
import { TagColorDot } from '../../tag-colors/TagColorDot';
import { tagColorSchema } from '../../tag-colors/schemas';

/** An empty selection restores the automatic tile or uncolored option. */
export const ColorSelect = ({
  disabled,
  option,
  onChange,
  value,
}: {
  disabled: boolean;
  option?: string;
  onChange: (color?: TagColor) => void;
  value?: TagColor;
}) => {
  const { t } = useTranslation();
  const label = t('blueprintVisual.settings.color');
  return (
    <TextField
      select
      size="small"
      disabled={disabled}
      label={label}
      value={value ?? ''}
      onChange={(event) =>
        onChange(tagColorSchema.safeParse(event.target.value).data)
      }
      slotProps={{
        inputLabel: { shrink: true },
        select: {
          displayEmpty: true,
          SelectDisplayProps: {
            'aria-labelledby': undefined,
            'aria-label': option
              ? t('blueprintVisual.settings.colorFor', { option })
              : label,
          },
        },
      }}
    >
      <MenuItem value="">{t('blueprintVisual.settings.defaultColor')}</MenuItem>
      {tagColorCodes.map((color) => (
        <MenuItem key={color} value={color}>
          <Box
            component="span"
            sx={{ display: 'inline-flex', alignItems: 'center', gap: 1 }}
          >
            <TagColorDot color={color} />
            {t(`workspace.tagColorNames.${color}`)}
          </Box>
        </MenuItem>
      ))}
    </TextField>
  );
};

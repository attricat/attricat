import { Box, Button, Stack, TextField, Typography } from '@mui/material';
import { PlusIcon, Trash2Icon } from 'lucide-react';
import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { compactIconSize } from '../../../components/iconSizes';
import type { ChoiceOption } from '../../records/choices';
import { ColorSelect } from './ColorSelect';
import { newChoiceOption } from '../codes';
import { LabeledIconButton } from '../../../components/LabeledIconButton';
import { isComposing } from '../../../components/isComposing';

/**
 * The options of a choice field. Until the attribute is saved, each code
 * follows its label; afterwards codes stay, so records keep their value.
 */
export const ChoiceOptionsEditor = ({
  codesFollowLabels,
  disabled,
  onChange,
  options,
}: {
  codesFollowLabels: boolean;
  disabled: boolean;
  onChange: (options: ChoiceOption[]) => void;
  options: readonly ChoiceOption[];
}) => {
  const { t } = useTranslation();
  const [label, setLabel] = useState('');
  const add = () => {
    if (!label.trim()) return;
    onChange([...options, newChoiceOption(label.trim(), options)]);
    setLabel('');
  };
  return (
    <Box>
      <Typography component="h4" sx={{ mb: 1 }} variant="subtitle2">
        {t('blueprintVisual.choices.title')}
      </Typography>
      <Stack spacing={1.5}>
        {options.map((option, index) => (
          <Stack
            direction="row"
            // Codes can follow labels while typing; keep the field focused.
            key={index}
            spacing={1}
            sx={{ alignItems: 'center' }}
          >
            <TextField
              disabled={disabled}
              helperText={t('blueprintVisual.choices.code', {
                code: option.code,
              })}
              label={t('blueprintVisual.choices.labelFor', {
                code: option.code,
              })}
              onChange={(event) => {
                const label = event.target.value;
                const others = options.filter(
                  (_, position) => position !== index,
                );
                onChange(
                  options.map((item, position) =>
                    position !== index
                      ? item
                      : codesFollowLabels && label.trim()
                        ? { ...item, ...newChoiceOption(label, others) }
                        : { ...item, label },
                  ),
                );
              }}
              placeholder={option.code}
              size="small"
              sx={{ flexGrow: 1 }}
              value={option.label}
            />
            <ColorSelect
              disabled={disabled}
              option={option.label || option.code}
              value={option.color}
              onChange={(color) =>
                onChange(
                  options.map((item, position) =>
                    position === index ? { ...item, color } : item,
                  ),
                )
              }
            />
            <LabeledIconButton
              label={t('blueprintVisual.choices.remove', {
                option: option.label || option.code,
              })}
              onClick={() =>
                onChange(options.filter((_, position) => position !== index))
              }
              disabled={disabled || options.length === 1}
            >
              <Trash2Icon aria-hidden size={compactIconSize} />
            </LabeledIconButton>
          </Stack>
        ))}
        <Stack direction="row" spacing={1} sx={{ alignItems: 'flex-start' }}>
          <TextField
            disabled={disabled}
            label={t('blueprintVisual.choices.newLabel')}
            onChange={(event) => setLabel(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === 'Enter' && !isComposing(event)) {
                event.preventDefault();
                add();
              }
            }}
            size="small"
            sx={{ flexGrow: 1 }}
            value={label}
          />
          <Button
            disabled={disabled || !label.trim()}
            onClick={add}
            startIcon={<PlusIcon aria-hidden size={compactIconSize} />}
          >
            {t('blueprintVisual.choices.add')}
          </Button>
        </Stack>
      </Stack>
    </Box>
  );
};

import {
  Autocomplete,
  TextField,
  type AutocompleteRenderInputParams,
  type SxProps,
} from '@mui/material';
import { useTranslation } from 'react-i18next';
import { lexiconText } from '../../lexicon/lexicon';

/** A blueprint a link attribute may point to. */
export type TargetOption = { code: string; name: string };

/**
 * The blueprints a link attribute points to: several, or one where only one
 * is allowed. Empty allows records of any blueprint.
 */
export const TargetBlueprintsField = ({
  disabled,
  multiple,
  onChange,
  options,
  size,
  sx,
  value,
}: {
  disabled?: boolean;
  multiple: boolean;
  onChange: (targets: string[]) => void;
  options: readonly TargetOption[];
  size?: 'small';
  sx?: SxProps;
  value: readonly string[];
}) => {
  const { t } = useTranslation();
  const codes = options.map(({ code }) => code);
  const common = {
    disabled,
    getOptionLabel: (code: string) => {
      const target = options.find((item) => item.code === code);
      return target ? `${lexiconText(target.name)} (${code})` : code;
    },
    options: codes,
    renderInput: (params: AutocompleteRenderInputParams) => (
      <TextField
        {...params}
        helperText={t('blueprintVisual.settings.targetsHelper')}
        label={t('blueprintVisual.settings.targets')}
        size={size}
      />
    ),
    sx,
  };
  return multiple ? (
    <Autocomplete
      {...common}
      multiple
      onChange={(_, targets) => onChange(targets)}
      value={[...value]}
    />
  ) : (
    <Autocomplete
      {...common}
      onChange={(_, target) => onChange(target ? [target] : [])}
      value={value[0] ?? null}
    />
  );
};

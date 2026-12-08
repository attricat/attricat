import {
  Alert,
  FormControl,
  InputLabel,
  MenuItem,
  Select,
  Stack,
  Typography,
} from '@mui/material';
import { useId, useMemo } from 'react';
import { useTranslation } from 'react-i18next';
import { useSavePreferences } from '../../app/accountPreferences';
import { errorMessage } from '../../api/errors';
import { useActiveLanguage } from '../../i18n/useActiveLanguage';
import {
  formatLocales,
  useFormatLocalePreference,
} from '../../numbers/formatLocale';
import { formatNumber } from '../../numbers/numberFormat';
import { useNumberFormat } from '../../numbers/useNumberFormat';
import {
  numberFormatPickerMaxWidth,
  numberFormatSample,
  numberFormatYearSample,
} from './constants';

/** The option that follows the interface language; never a locale tag. */
const automatic = 'automatic';

/** A locale's name in the interface language, falling back to its tag. */
const localeName = (locale: string, language: string) => {
  try {
    return (
      new Intl.DisplayNames([language], { type: 'language' }).of(locale) ??
      locale
    );
  } catch {
    return locale;
  }
};

/** Stores the account's regional format, used by every rendered number. */
export const NumberFormatPreference = ({ disabled }: { disabled: boolean }) => {
  const { t } = useTranslation();
  const labelId = useId();
  const language = useActiveLanguage();
  const preferred = useFormatLocalePreference((state) => state.preference);
  const number = useNumberFormat();
  const save = useSavePreferences();
  const options = useMemo(() => {
    // A stored format the list lacks, set through the API, stays selectable.
    const locales: readonly string[] =
      preferred && !formatLocales.some((locale) => locale === preferred)
        ? [preferred, ...formatLocales]
        : formatLocales;
    return locales
      .map((locale) => ({
        value: locale,
        name: localeName(locale, language),
        sample: formatNumber(numberFormatSample, { locale }),
      }))
      .sort((left, right) => left.name.localeCompare(right.name, language));
  }, [language, preferred]);

  return (
    <Stack spacing={2}>
      {save.isError && (
        <Alert severity="error">
          {t('numberFormat.saveFailed', { message: errorMessage(save.error) })}
        </Alert>
      )}
      <FormControl
        disabled={disabled || save.isPending}
        sx={{ maxWidth: numberFormatPickerMaxWidth, width: '100%' }}
      >
        <InputLabel id={labelId}>{t('numberFormat.label')}</InputLabel>
        <Select
          label={t('numberFormat.label')}
          labelId={labelId}
          onChange={(event) =>
            save.mutate({
              format_locale:
                event.target.value === automatic ? null : event.target.value,
            })
          }
          value={preferred ?? automatic}
        >
          <MenuItem value={automatic}>
            {t('numberFormat.automatic', {
              sample: formatNumber(numberFormatSample, { locale: language }),
            })}
          </MenuItem>
          {options.map((option) => (
            <MenuItem key={option.value} value={option.value}>
              {t('numberFormat.option', option)}
            </MenuItem>
          ))}
        </Select>
      </FormControl>
      <Typography color="textSecondary" variant="body2">
        {t('numberFormat.preview', {
          number: number.format(numberFormatSample),
          year: number.format(numberFormatYearSample),
        })}
      </Typography>
    </Stack>
  );
};

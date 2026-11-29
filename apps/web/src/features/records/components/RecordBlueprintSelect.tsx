import { useQuery } from '@tanstack/react-query';
import { Alert, MenuItem, TextField, Typography } from '@mui/material';
import { useTranslation } from 'react-i18next';
import { lexiconText } from '../../lexicon/lexicon';
import { isExplorerListed } from '../explorerListing';
import { recordBlueprintsOptions } from '../queryOptions';

type Props = {
  onChange: (blueprintCode: string) => void;
  value: string;
};

/** Lets the user pick a blueprint before a record form can be shown. */
export const RecordBlueprintSelect = ({ onChange, value }: Props) => {
  const { t } = useTranslation();
  const blueprints = useQuery(recordBlueprintsOptions());
  return (
    <>
      <Typography variant="h6">{t('records.chooseBlueprint')}</Typography>
      <TextField
        select
        required
        label={t('records.blueprint')}
        onChange={(event) => onChange(event.target.value)}
        value={value}
      >
        <MenuItem value="">{t('records.selectBlueprint')}</MenuItem>
        {/* Unlisted blueprints, such as order lines, are created from
            the record they belong to; one already chosen stays. */}
        {(blueprints.data ?? [])
          .filter((option) => isExplorerListed(option) || option.code === value)
          .map((option) => (
            <MenuItem key={option.code} value={option.code}>
              {t('records.blueprintOption', {
                name: lexiconText(option.name),
                code: option.code,
              })}
            </MenuItem>
          ))}
      </TextField>
      {blueprints.isError && (
        <Alert severity="error">{t('records.couldNotLoadBlueprints')}</Alert>
      )}
    </>
  );
};

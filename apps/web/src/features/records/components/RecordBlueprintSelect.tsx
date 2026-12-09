import { useQuery } from '@tanstack/react-query';
import {
  Alert,
  Autocomplete,
  TextField,
  Typography,
  createFilterOptions,
} from '@mui/material';
import { useTranslation } from 'react-i18next';
import { lexiconText } from '../../lexicon/lexicon';
import { isExplorerListed } from '../explorerListing';
import { mayCreate, useCreatableBlueprints } from '../creatable';
import { recordBlueprintsOptions } from '../queryOptions';
import { isArchivedBlueprint } from '../../blueprints/archivedBlueprints';

// Labels hold both the name and the code, so either finds a blueprint.
const filterByLabel = createFilterOptions<string>({ trim: true });

type Props = {
  onChange: (blueprintCode: string) => void;
  value: string;
};

/** Lets the user pick a blueprint before a record form can be shown. */
export const RecordBlueprintSelect = ({ onChange, value }: Props) => {
  const { t } = useTranslation();
  const blueprints = useQuery(recordBlueprintsOptions());
  // Archived blueprints take no new records; one already chosen stays.
  const listed = (blueprints.data ?? []).filter(
    (option) =>
      (isExplorerListed(option) && !isArchivedBlueprint(option)) ||
      option.code === value,
  );
  const creatable = useCreatableBlueprints(listed.map((option) => option.code));
  // Unlisted blueprints, such as order lines, are created from the record
  // they belong to, and ones with nothing to fill in by the server; one
  // already chosen stays.
  const options = listed
    .map((option) => option.code)
    .filter((code) => mayCreate(creatable, code) || code === value);
  const optionLabel = (code: string) => {
    const blueprint = listed.find((option) => option.code === code);
    return blueprint
      ? t('records.blueprintOption', {
          name: lexiconText(blueprint.name),
          code,
        })
      : code;
  };
  return (
    <>
      <Typography variant="h6">{t('records.chooseBlueprint')}</Typography>
      <Autocomplete
        autoHighlight
        filterOptions={filterByLabel}
        getOptionKey={(code) => code}
        getOptionLabel={optionLabel}
        loading={blueprints.isPending}
        loadingText={t('records.loadingBlueprints')}
        noOptionsText={t('records.noMatchingBlueprints')}
        onChange={(_, code) => onChange(code ?? '')}
        options={options}
        renderInput={(params) => (
          <TextField
            {...params}
            label={t('records.blueprint')}
            placeholder={t('records.selectBlueprint')}
            required
          />
        )}
        value={value || null}
      />
      {blueprints.isError && (
        <Alert severity="error">{t('records.couldNotLoadBlueprints')}</Alert>
      )}
    </>
  );
};

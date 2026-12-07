import {
  Checkbox,
  FormControlLabel,
  MenuItem,
  Stack,
  TextField,
} from '@mui/material';
import { useTranslation } from 'react-i18next';
import { setExplorer } from '../viewEdits';
import type { ExplorerView } from '../viewModel';
import { pathLabel, type FieldPathOption } from '../fieldPaths';

/** Values of the browse panel choice that are not a path. */
const browseChoices = {
  automatic: '',
  closed: 'false',
} as const;

/** The Explorer's defaults for the blueprint. */
export const ExplorerViewEditor = ({
  definition,
  disabled,
  explorer,
  onChange,
  options,
}: {
  definition: string;
  disabled: boolean;
  explorer?: ExplorerView;
  onChange: (definition: string) => void;
  options: readonly FieldPathOption[];
}) => {
  const { t } = useTranslation();
  const browseBy = explorer?.browseBy;
  const value =
    browseBy === false
      ? browseChoices.closed
      : (browseBy ?? browseChoices.automatic);
  // A path the options do not list, such as a longer one, stays choosable.
  const listed =
    typeof browseBy === 'string' &&
    !options.some(({ path }) => path === browseBy)
      ? [...options, { label: browseBy, path: browseBy }]
      : options;
  return (
    <Stack spacing={2}>
      <TextField
        disabled={disabled}
        helperText={t('blueprintVisual.views.explorer.browseByHelper')}
        label={t('blueprintVisual.views.explorer.browseBy')}
        onChange={(event) => {
          const next = event.target.value;
          onChange(
            setExplorer(definition, {
              browseBy:
                next === browseChoices.automatic
                  ? null
                  : next === browseChoices.closed
                    ? false
                    : next,
            }),
          );
        }}
        select
        size="small"
        // The default choice has an empty value, which still shows.
        slotProps={{
          inputLabel: { shrink: true },
          select: { displayEmpty: true },
        }}
        value={value}
      >
        <MenuItem value={browseChoices.automatic}>
          {t('blueprintVisual.views.explorer.automatic')}
        </MenuItem>
        <MenuItem value={browseChoices.closed}>
          {t('blueprintVisual.views.explorer.closed')}
        </MenuItem>
        {listed.map(({ path }) => (
          <MenuItem key={path} value={path}>
            {pathLabel(listed, path)}
          </MenuItem>
        ))}
      </TextField>
      <FormControlLabel
        control={
          <Checkbox
            checked={explorer?.listed ?? true}
            disabled={disabled}
            onChange={(event) =>
              onChange(
                setExplorer(definition, { listed: event.target.checked }),
              )
            }
            size="small"
          />
        }
        label={t('blueprintVisual.views.explorer.listed')}
      />
    </Stack>
  );
};

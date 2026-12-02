import {
  Autocomplete,
  Box,
  TextField,
  createFilterOptions,
} from '@mui/material';
import { useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { lexiconText } from '../lexicon/lexicon';
import type { Blueprint } from '../records/api';
import { isExplorerListed } from '../records/explorerListing';
import { blueprintSelectWidth } from './constants';

/** The option that browses every blueprint instead of one. */
const allBlueprintsCode = '';

/**
 * The option that reveals unlisted blueprints. Blueprint codes never contain
 * a colon, so it cannot name one.
 */
const showAllBlueprintsCode = ':show-all-blueprints';

// Labels hold both the name and the code, so either finds a blueprint.
const filterByLabel = createFilterOptions<string>({ trim: true });

type Props = {
  blueprints: Blueprint[];
  /** The chosen blueprint's code, or an empty string for all blueprints. */
  value: string;
  onChange: (code: string) => void;
};

/**
 * Chooses the blueprint to browse from a list narrowed by typing. Blueprints
 * with views.explorer.listed: false stay out of the list until the person
 * asks for every blueprint; the list and the typed text stay meanwhile.
 */
export const ExplorerBlueprintPicker = ({
  blueprints,
  value,
  onChange,
}: Props) => {
  const { t } = useTranslation();
  const [showAll, setShowAll] = useState(false);
  const [open, setOpen] = useState(false);
  const [inputValue, setInputValue] = useState('');
  const keepOpen = useRef(false);

  const listedBlueprints = blueprints.filter(isExplorerListed);
  const shownBlueprints = showAll ? blueprints : listedBlueprints;
  const unlistedCount = blueprints.length - listedBlueprints.length;
  const offersShowAll = !showAll && unlistedCount > 0;
  const optionLabel = (code: string) => {
    if (code === allBlueprintsCode) return t('explorer.allBlueprints');
    if (code === showAllBlueprintsCode)
      return t('explorer.showAllBlueprints', { count: unlistedCount });
    const blueprint = blueprints.find((candidate) => candidate.code === code);
    return blueprint
      ? t('explorer.blueprintOption', {
          code,
          name: lexiconText(blueprint.name),
        })
      : code;
  };
  const shownCodes = shownBlueprints.map((blueprint) => blueprint.code);
  // Options are plain codes: the input would drop the typed text whenever a
  // render replaced an option object it holds as its value.
  const options = [
    allBlueprintsCode,
    // Keeps a saved or linked blueprint selectable while the list loads,
    // after it was unpublished, or when it is not listed.
    ...(value !== allBlueprintsCode && !shownCodes.includes(value)
      ? [value]
      : []),
    ...shownCodes,
    ...(offersShowAll ? [showAllBlueprintsCode] : []),
  ];

  return (
    <Autocomplete
      autoHighlight
      disableClearable
      // Typing never hides the way to the unlisted blueprints.
      filterOptions={(items, state) => [
        ...filterByLabel(
          items.filter((code) => code !== showAllBlueprintsCode),
          state,
        ),
        ...(offersShowAll ? [showAllBlueprintsCode] : []),
      ]}
      getOptionKey={(code) => code}
      getOptionLabel={optionLabel}
      inputValue={inputValue}
      noOptionsText={t('explorer.noMatchingBlueprints')}
      onChange={(_, code) => {
        if (code === showAllBlueprintsCode) {
          keepOpen.current = true;
          setShowAll(true);
          // Choosing an option puts its label in the input; keep the text
          // typed so far, which still narrows the longer list.
          setInputValue(inputValue);
          return;
        }
        onChange(code);
      }}
      onClose={() => {
        if (keepOpen.current) {
          keepOpen.current = false;
          return;
        }
        setOpen(false);
      }}
      onInputChange={(_, text) => setInputValue(text)}
      onOpen={() => setOpen(true)}
      open={open}
      options={options}
      renderInput={(params) => (
        <TextField {...params} label={t('explorer.selectBlueprint')} />
      )}
      renderOption={({ key, ...props }, code) => (
        <Box
          component="li"
          key={key}
          {...props}
          sx={{
            // Codes are long words without a place to break.
            overflowWrap: 'anywhere',
            ...(code === showAllBlueprintsCode && {
              color: 'text.secondary',
            }),
          }}
        >
          {optionLabel(code)}
        </Box>
      )}
      sx={{ flexShrink: 0, width: blueprintSelectWidth }}
      value={value}
    />
  );
};

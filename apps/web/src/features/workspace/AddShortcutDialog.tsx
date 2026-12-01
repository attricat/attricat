import { Autocomplete, TextField } from '@mui/material';
import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { FormDialog } from '../../components/FormDialog';
import { lexiconText } from '../lexicon/lexicon';

type Blueprint = { code: string; name: string };

/** Asks which blueprint a new shortcut links to, among those without one. */
export const AddShortcutDialog = ({
  blueprints,
  onAdd,
  onClose,
}: {
  /** The blueprints no shortcut links to yet. */
  blueprints: readonly Blueprint[];
  onAdd: (blueprintCode: string) => void;
  onClose: () => void;
}) => {
  const { t } = useTranslation();
  const [selected, setSelected] = useState<Blueprint | null>(null);
  const label = (blueprint: Blueprint) =>
    t('workspace.blueprintOption', {
      name: lexiconText(blueprint.name),
      code: blueprint.code,
    });
  return (
    <FormDialog
      description={t('workspace.addShortcutDescription')}
      isPending={false}
      onClose={onClose}
      onSubmit={() => {
        if (selected) onAdd(selected.code);
      }}
      submitDisabled={!selected}
      submitLabel={t('workspace.addShortcut')}
      title={t('workspace.addShortcut')}
    >
      <Autocomplete
        getOptionLabel={label}
        isOptionEqualToValue={(option, value) => option.code === value.code}
        onChange={(_, value) => setSelected(value)}
        options={blueprints}
        renderInput={(params) => (
          <TextField
            {...params}
            label={t('workspace.navigationBlueprint')}
            sx={{ mt: 2 }}
          />
        )}
        value={selected}
      />
    </FormDialog>
  );
};

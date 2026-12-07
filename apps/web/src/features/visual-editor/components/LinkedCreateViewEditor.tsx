import {
  Autocomplete,
  Button,
  MenuItem,
  Stack,
  TextField,
} from '@mui/material';
import { PlusIcon } from 'lucide-react';
import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { compactIconSize } from '../../../components/iconSizes';
import { attributeLabel } from '../../records/recordDisplay';
import {
  addLinkedCreateAction,
  moveLinkedCreateAction,
  removeLinkedCreateAction,
} from '../viewEdits';
import type { LinkedCreateAction } from '../viewModel';
import { fieldKinds, maxLinkedCreateActions } from '../constants';
import type { CatalogueBlueprint } from '../fieldPaths';
import { SortableList } from './SortableList';

/**
 * "New …" items of the record page's Actions menu, each creating a record
 * of another blueprint already linked to this one.
 */
export const LinkedCreateViewEditor = ({
  actions,
  blueprintCode,
  catalogue,
  definition,
  disabled,
  onChange,
}: {
  actions: readonly LinkedCreateAction[];
  blueprintCode: string;
  catalogue: ReadonlyMap<string, CatalogueBlueprint>;
  definition: string;
  disabled: boolean;
  onChange: (definition: string) => void;
}) => {
  const { t } = useTranslation();
  const [source, setSource] = useState<CatalogueBlueprint | null>(null);
  const [field, setField] = useState('');
  const key = (action: LinkedCreateAction) =>
    `${action.sourceBlueprint}.${action.field}`;
  const taken = new Set(actions.map(key));
  // Relationships of the source that can point at this blueprint.
  const fields = (source?.attributes ?? []).filter(
    (attribute) =>
      attribute.kind === fieldKinds.link &&
      (attribute.targets.length === 0 ||
        attribute.targets.includes(blueprintCode)) &&
      !taken.has(
        key({ field: attribute.code, sourceBlueprint: source?.code ?? '' }),
      ),
  );
  const full = actions.length >= maxLinkedCreateActions;
  const sourceName = (code: string) => catalogue.get(code)?.name ?? code;
  return (
    <Stack spacing={2}>
      {actions.length > 0 && (
        <SortableList
          disabled={disabled}
          items={actions.map((action) => {
            const attribute = catalogue
              .get(action.sourceBlueprint)
              ?.attributes.find(({ code }) => code === action.field);
            return {
              id: key(action),
              label: t('blueprintVisual.views.linkedCreate.action', {
                blueprint: sourceName(action.sourceBlueprint),
              }),
              secondary: t('blueprintVisual.views.linkedCreate.through', {
                field: attribute ? attributeLabel(attribute) : action.field,
              }),
            };
          })}
          label={t('blueprintVisual.views.linkedCreate.actions')}
          onMove={(from, to) =>
            onChange(moveLinkedCreateAction(definition, from, to))
          }
          onRemove={(index) =>
            onChange(removeLinkedCreateAction(definition, index))
          }
        />
      )}
      <Stack direction={{ sm: 'row' }} spacing={2}>
        <Autocomplete
          disabled={disabled || full}
          getOptionLabel={(option) => option.name}
          isOptionEqualToValue={(option, value) => option.code === value.code}
          onChange={(_, value) => {
            setSource(value);
            setField('');
          }}
          options={[...catalogue.values()]}
          renderInput={(params) => (
            <TextField
              {...params}
              label={t('blueprintVisual.views.linkedCreate.source')}
              size="small"
            />
          )}
          size="small"
          sx={{ flex: 1 }}
          value={source}
        />
        <TextField
          disabled={disabled || full || !source || fields.length === 0}
          helperText={
            source && fields.length === 0
              ? t('blueprintVisual.views.linkedCreate.noField')
              : undefined
          }
          label={t('blueprintVisual.views.linkedCreate.field')}
          onChange={(event) => setField(event.target.value)}
          select
          size="small"
          sx={{ flex: 1 }}
          value={field}
        >
          {fields.map((attribute) => (
            <MenuItem key={attribute.code} value={attribute.code}>
              {attributeLabel(attribute)}
            </MenuItem>
          ))}
        </TextField>
        <Button
          disabled={disabled || full || !source || !field}
          onClick={() => {
            if (!source || !field) return;
            onChange(
              addLinkedCreateAction(definition, {
                field,
                sourceBlueprint: source.code,
              }),
            );
            setSource(null);
            setField('');
          }}
          startIcon={<PlusIcon aria-hidden size={compactIconSize} />}
          sx={{ alignSelf: 'flex-start', flexShrink: 0, minHeight: 40 }}
          variant="outlined"
        >
          {t('blueprintVisual.views.linkedCreate.add')}
        </Button>
      </Stack>
    </Stack>
  );
};

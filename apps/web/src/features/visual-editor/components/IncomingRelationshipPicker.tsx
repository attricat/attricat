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
import { fieldKinds } from '../constants';
import type { CatalogueBlueprint } from '../fieldPaths';
import { relationshipKey, type IncomingRelationship } from '../layoutModel';

/** A small outlined field's height, which the Add button matches beside it. */
const smallFieldHeight = 40;

/** A relationship of a source blueprint that links its records to this one. */
type SourceRelationship = Pick<
  IncomingRelationship,
  'field' | 'sourceBlueprint'
>;

/**
 * Chooses a source blueprint, then the relationship of it that points at
 * `blueprintCode`, and adds the pair.
 */
export const IncomingRelationshipPicker = ({
  addLabel,
  blueprintCode,
  catalogue,
  disabled,
  onAdd,
  sourceLabel,
  taken = new Set(),
  vertical = false,
}: {
  addLabel: string;
  blueprintCode: string;
  catalogue: ReadonlyMap<string, CatalogueBlueprint>;
  disabled: boolean;
  onAdd: (relationship: SourceRelationship) => void;
  /** What the source blueprint is to the user, such as the new record's. */
  sourceLabel: string;
  /** Relationships already chosen, by `relationshipKey`. */
  taken?: ReadonlySet<string>;
  /** Stacks its controls, for a narrow place such as block settings. */
  vertical?: boolean;
}) => {
  const { t } = useTranslation();
  const [source, setSource] = useState<CatalogueBlueprint | null>(null);
  const [field, setField] = useState('');
  // Relationships of the source that can point at this blueprint.
  const fields = (source?.attributes ?? []).filter(
    (attribute) =>
      attribute.kind === fieldKinds.link &&
      (attribute.targets.length === 0 ||
        attribute.targets.includes(blueprintCode)) &&
      !taken.has(
        relationshipKey({
          field: attribute.code,
          sourceBlueprint: source?.code ?? '',
        }),
      ),
  );
  return (
    <Stack direction={vertical ? 'column' : { sm: 'row' }} spacing={2}>
      <Autocomplete
        disabled={disabled}
        getOptionKey={(option) => option.code}
        getOptionLabel={(option) => option.name}
        isOptionEqualToValue={(option, value) => option.code === value.code}
        onChange={(_, value) => {
          setSource(value);
          setField('');
        }}
        options={[...catalogue.values()]}
        renderInput={(params) => (
          <TextField {...params} label={sourceLabel} size="small" />
        )}
        size="small"
        sx={{ flex: 1 }}
        value={source}
      />
      <TextField
        disabled={disabled || !source || fields.length === 0}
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
        disabled={disabled || !source || !field}
        onClick={() => {
          if (!source || !field) return;
          onAdd({ field, sourceBlueprint: source.code });
          setSource(null);
          setField('');
        }}
        startIcon={<PlusIcon aria-hidden size={compactIconSize} />}
        sx={{
          alignSelf: 'flex-start',
          flexShrink: 0,
          minHeight: smallFieldHeight,
        }}
        variant="outlined"
      >
        {addLabel}
      </Button>
    </Stack>
  );
};

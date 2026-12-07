import { Autocomplete, TextField } from '@mui/material';
import { useTranslation } from 'react-i18next';
import { attributeLabel } from '../../records/recordDisplay';
import { setDropdownFields } from '../definitionEdits';
import type { VisualBlueprint } from '../visualModel';
import { fieldKinds, type FieldKind } from '../constants';
import { EditorSection } from './EditorSection';

/** Kinds whose value can name a record in a relationship picker. */
const labelKinds: ReadonlySet<FieldKind> = new Set([
  fieldKinds.text,
  fieldKinds.choice,
  fieldKinds.number,
  fieldKinds.integer,
  fieldKinds.date,
  fieldKinds.datetime,
  fieldKinds.time,
  fieldKinds.status,
  fieldKinds.included,
]);

/** The fields that name a record of the blueprint in relationship pickers. */
export const PickerLabelSection = ({
  blueprint,
  definition,
  onChange,
  readOnly,
}: {
  blueprint: VisualBlueprint;
  definition: string;
  onChange: (definition: string) => void;
  readOnly: boolean;
}) => {
  const { t } = useTranslation();
  const missing = blueprint.dropdownFields.length === 0;
  return (
    <EditorSection
      description={t('blueprintVisual.picker.description')}
      title={t('blueprintVisual.picker.title')}
    >
      <Autocomplete
        disabled={readOnly}
        getOptionLabel={(code) => {
          const attribute = blueprint.attributes.find(
            (item) => item.code === code,
          );
          return attribute ? attributeLabel(attribute) : code;
        }}
        multiple
        onChange={(_, fields) =>
          onChange(setDropdownFields(definition, fields))
        }
        options={blueprint.attributes
          .filter(({ kind }) => labelKinds.has(kind))
          .map(({ code }) => code)}
        renderInput={(params) => (
          <TextField
            {...params}
            error={missing}
            helperText={
              missing ? t('blueprintVisual.picker.missing') : undefined
            }
            label={t('blueprintVisual.picker.fields')}
            size="small"
          />
        )}
        value={blueprint.dropdownFields}
      />
    </EditorSection>
  );
};

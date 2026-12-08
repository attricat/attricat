import { Stack } from '@mui/material';
import { useTranslation } from 'react-i18next';
import { listItemIds, moveItemTo } from '../listOrder';
import { pathLabel, type FieldPathOption } from '../fieldPaths';
import { AddFieldPicker } from './AddFieldPicker';
import { CommitTextField } from './CommitTextField';
import { SortableList } from './SortableList';
import type { DefinitionPath } from './showInYamlContext';

/**
 * The fields of a view that lists them, such as the picker label: their
 * order, adding and removing them, and the separator between their values.
 */
export const FieldListViewEditor = ({
  disabled,
  fields,
  onFieldsChange,
  onSeparatorChange,
  options,
  removable,
  separator,
  yamlPath,
}: {
  disabled: boolean;
  fields: readonly string[];
  onFieldsChange: (fields: string[]) => void;
  /** Set for a view that joins its values into one label. */
  onSeparatorChange?: (separator: string) => void;
  options: readonly FieldPathOption[];
  /** Whether its fields can be removed, such as when one must stay. */
  removable?: boolean;
  separator?: string;
  /** Where the field list is in the definition. */
  yamlPath?: DefinitionPath;
}) => {
  const { t } = useTranslation();
  const listed = new Set(fields);
  const ids = listItemIds(fields);
  return (
    <Stack spacing={2}>
      {fields.length > 0 && (
        <SortableList
          disabled={disabled}
          items={fields.map((field, index) => ({
            id: ids[index],
            label: pathLabel(options, field),
            secondary: field,
          }))}
          label={t('blueprintVisual.views.fieldList')}
          removable={removable}
          yamlPath={yamlPath}
          onMove={(from, to) => onFieldsChange(moveItemTo(fields, from, to))}
          onRemove={(index) =>
            onFieldsChange(fields.filter((_, position) => position !== index))
          }
        />
      )}
      <AddFieldPicker
        disabled={disabled}
        label={t('blueprintVisual.views.addField')}
        onAdd={(field) => {
          if (!listed.has(field)) onFieldsChange([...fields, field]);
        }}
        options={options.filter(({ path }) => !listed.has(path))}
      />
      {onSeparatorChange && (
        <CommitTextField
          disabled={disabled}
          helperText={t('blueprintVisual.views.separatorHelper')}
          label={t('blueprintVisual.views.separator')}
          onCommit={onSeparatorChange}
          size="small"
          value={separator ?? ''}
        />
      )}
    </Stack>
  );
};

import { Checkbox, FormControlLabel, Stack } from '@mui/material';
import { useTranslation } from 'react-i18next';
import { lexiconText } from '../../lexicon/lexicon';
import {
  addTableColumn,
  changeTableColumn,
  moveTableColumn,
  removeTableColumn,
} from '../viewEdits';
import { columnRenderers, type TableColumn } from '../viewModel';
import { definitionKeys, fieldKinds } from '../constants';
import { viewBlockTypes } from '../../views/schemas';
import { pathLabel, pathSeparator, type FieldPathOption } from '../fieldPaths';
import type { VisualBlueprint } from '../visualModel';
import { AddFieldPicker } from './AddFieldPicker';
import { CommitTextField } from './CommitTextField';
import { SeeInYamlChip } from './SeeInYamlChip';
import { SortableList } from './SortableList';

/** The settings of one column, below its name. */
const ColumnSettings = ({
  blueprint,
  column,
  disabled,
  onChange,
}: {
  blueprint: VisualBlueprint;
  column: TableColumn;
  disabled: boolean;
  onChange: (change: Parameters<typeof changeTableColumn>[2]) => void;
}) => {
  const { t } = useTranslation();
  const local = blueprint.attributes.find(({ code }) => code === column.field);
  // Values of a path or a relationship come from other records to open.
  const linkable =
    column.field.includes(pathSeparator) || local?.kind === fieldKinds.link;
  const image =
    local?.kind === fieldKinds.file ||
    column.renderer !== columnRenderers.plain;
  return (
    <Stack
      direction={{ sm: 'row' }}
      spacing={2}
      sx={{ alignItems: { sm: 'center' } }}
    >
      <CommitTextField
        disabled={disabled}
        label={t('blueprintVisual.views.table.label')}
        onCommit={(label) => onChange({ label: label.trim() })}
        placeholder={t('blueprintVisual.views.table.labelPlaceholder')}
        size="small"
        slotProps={{ inputLabel: { shrink: true } }}
        sx={{ flexGrow: 1 }}
        value={column.label ?? ''}
      />
      {linkable && (
        <FormControlLabel
          control={
            <Checkbox
              checked={column.link}
              disabled={disabled}
              onChange={(event) => onChange({ link: event.target.checked })}
              size="small"
            />
          }
          label={t('blueprintVisual.views.table.link')}
        />
      )}
      {image && column.renderer !== columnRenderers.other && (
        <FormControlLabel
          control={
            <Checkbox
              checked={column.renderer === columnRenderers.thumbnail}
              disabled={disabled}
              onChange={(event) =>
                onChange({
                  renderer: event.target.checked
                    ? columnRenderers.thumbnail
                    : columnRenderers.plain,
                })
              }
              size="small"
            />
          }
          label={t('blueprintVisual.views.table.thumbnail')}
        />
      )}
    </Stack>
  );
};

/** The Explorer's result columns. */
export const TableViewEditor = ({
  blueprint,
  columns,
  definition,
  disabled,
  onChange,
  options,
}: {
  blueprint: VisualBlueprint;
  columns: readonly TableColumn[];
  definition: string;
  disabled: boolean;
  onChange: (definition: string) => void;
  options: readonly FieldPathOption[];
}) => {
  const { t } = useTranslation();
  const shown = new Set(columns.map(({ field }) => field));
  const repeated = new Set(
    columns
      .map(({ field }) => field)
      .filter((field, index, fields) => fields.indexOf(field) !== index),
  );
  return (
    <Stack spacing={2}>
      {columns.length > 0 && (
        <SortableList
          disabled={disabled}
          items={columns.map((column, index) => ({
            adornment:
              column.otherKeys.length > 0 ||
              column.renderer === columnRenderers.other ? (
                <SeeInYamlChip
                  path={[
                    definitionKeys.views,
                    viewBlockTypes.table,
                    definitionKeys.columns,
                    index,
                  ]}
                />
              ) : undefined,
            details: (
              <ColumnSettings
                blueprint={blueprint}
                column={column}
                disabled={disabled}
                onChange={(change) =>
                  onChange(changeTableColumn(definition, index, change))
                }
              />
            ),
            // A repeated field is told apart by its position.
            id: repeated.has(column.field)
              ? `${column.field}#${index}`
              : column.field,
            label: column.label
              ? lexiconText(column.label)
              : pathLabel(options, column.field),
            secondary: column.field,
          }))}
          label={t('blueprintVisual.views.table.columns')}
          onMove={(from, to) => onChange(moveTableColumn(definition, from, to))}
          yamlPath={[
            definitionKeys.views,
            viewBlockTypes.table,
            definitionKeys.columns,
          ]}
          onRemove={(index) => onChange(removeTableColumn(definition, index))}
        />
      )}
      <AddFieldPicker
        disabled={disabled}
        freeSolo
        helperText={t('blueprintVisual.views.table.addHelper')}
        label={t('blueprintVisual.views.table.add')}
        onAdd={(field) => onChange(addTableColumn(definition, field))}
        options={options.filter(({ path }) => !shown.has(path))}
      />
    </Stack>
  );
};

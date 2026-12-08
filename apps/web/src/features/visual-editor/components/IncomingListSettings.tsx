import {
  Checkbox,
  FormControlLabel,
  MenuItem,
  Stack,
  TextField,
  Typography,
} from '@mui/material';
import { useTranslation } from 'react-i18next';
import { attributeLabel } from '../../records/recordDisplay';
import { incomingDisplays, namedViews } from '../../views/schemas';
import { definitionKeys, fieldKinds, incomingPageSizes } from '../constants';
import {
  addIncomingRelationship,
  moveIncomingRelationship,
  removeIncomingRelationship,
  setBlockSettings,
} from '../layoutEdits';
import {
  layoutKeys,
  offeredNewButtons,
  relationshipKey,
  type IncomingDisplay,
  type LayoutBlock,
} from '../layoutModel';
import { FieldListViewEditor } from './FieldListViewEditor';
import { IncomingRelationshipPicker } from './IncomingRelationshipPicker';
import { useLayoutEditor } from './layoutEditorContext';
import { SortableList } from './SortableList';

/**
 * What an incoming relationship list shows: the relationships whose records
 * it lists, and whether as links or as a table of one of them.
 */
export const IncomingListSettings = ({ block }: { block: LayoutBlock }) => {
  const { t } = useTranslation();
  const { blueprintCode, catalogue, definition, disabled, onChange } =
    useLayoutEditor();
  const incoming = block.incoming;
  const yamlPath = [definitionKeys.views, namedViews.detail, ...block.path];
  if (!incoming) return null;
  const { relationships } = incoming;
  const change = (settings: Parameters<typeof setBlockSettings>[2]) =>
    onChange(setBlockSettings(definition, block.path, settings));
  const table = incoming.display === incomingDisplays.table;
  const source = (code: string) => catalogue.get(code);
  const sourceName = (code: string) => source(code)?.name ?? code;
  const offered = offeredNewButtons(incoming);
  const fieldName = (sourceCode: string, field: string) => {
    const attribute = source(sourceCode)?.attributes.find(
      ({ code }) => code === field,
    );
    return attribute ? attributeLabel(attribute) : field;
  };
  // A table lists the records of its one relationship, but not the field
  // that links them here.
  const [only] = relationships;
  const columnOptions =
    table && only
      ? (source(only.sourceBlueprint)?.attributes ?? [])
          .filter(
            ({ code, kind }) =>
              code !== only.field && kind !== fieldKinds.other,
          )
          .map((attribute) => ({
            label: attributeLabel(attribute),
            path: attribute.code,
          }))
      : [];
  // A size set in YAML stays choosable.
  const pageSizes: readonly number[] =
    incoming.pageSize === undefined ||
    (incomingPageSizes as readonly number[]).includes(incoming.pageSize)
      ? incomingPageSizes
      : [...incomingPageSizes, incoming.pageSize].sort((a, b) => a - b);

  return (
    <Stack spacing={2}>
      <Typography variant="subtitle2">
        {t('blueprintVisual.layout.incoming.relationships')}
      </Typography>
      {relationships.length > 0 && (
        <SortableList
          disabled={disabled}
          items={relationships.map((relationship, index) => ({
            // A table has no New buttons; links offer one per relationship.
            adornment: !table && (
              <FormControlLabel
                control={
                  <Checkbox
                    checked={offered[index]}
                    disabled={disabled}
                    onChange={(event) =>
                      change({
                        newButtons: offered.map((on, position) =>
                          position === index ? event.target.checked : on,
                        ),
                      })
                    }
                    size="small"
                    slotProps={{
                      input: {
                        'aria-label': t(
                          'blueprintVisual.layout.incoming.newButtonFor',
                          {
                            blueprint: sourceName(relationship.sourceBlueprint),
                          },
                        ),
                      },
                    }}
                  />
                }
                label={t('blueprintVisual.layout.incoming.newButton')}
                sx={{ flexShrink: 0, mr: 0 }}
              />
            ),
            id: relationshipKey(relationship),
            label: sourceName(relationship.sourceBlueprint),
            secondary: t('blueprintVisual.views.linkedCreate.through', {
              field: fieldName(
                relationship.sourceBlueprint,
                relationship.field,
              ),
            }),
          }))}
          label={t('blueprintVisual.layout.incoming.relationships')}
          onMove={(from, to) =>
            onChange(moveIncomingRelationship(definition, block.path, from, to))
          }
          onRemove={(index) =>
            onChange(removeIncomingRelationship(definition, block.path, index))
          }
          // The list needs a relationship to show anything.
          removable={relationships.length > 1}
          yamlPath={[...yamlPath, layoutKeys.relationships]}
        />
      )}
      {/* A table lists one relationship; links list any number. */}
      {!table && (
        <IncomingRelationshipPicker
          addLabel={t('blueprintVisual.layout.incoming.add')}
          blueprintCode={blueprintCode}
          catalogue={catalogue}
          disabled={disabled}
          onAdd={(relationship) =>
            onChange(
              addIncomingRelationship(definition, block.path, relationship),
            )
          }
          sourceLabel={t('blueprintVisual.layout.incoming.source')}
          taken={new Set(relationships.map(relationshipKey))}
          vertical
        />
      )}
      <TextField
        disabled={disabled}
        helperText={
          !table && relationships.length !== 1
            ? t('blueprintVisual.layout.incoming.tableNeedsOne')
            : undefined
        }
        label={t('blueprintVisual.layout.incoming.display')}
        onChange={(event) =>
          change({ display: event.target.value as IncomingDisplay })
        }
        select
        size="small"
        value={incoming.display}
      >
        <MenuItem value={incomingDisplays.links}>
          {t('blueprintVisual.layout.incoming.displays.links')}
        </MenuItem>
        <MenuItem
          disabled={relationships.length !== 1}
          value={incomingDisplays.table}
        >
          {t('blueprintVisual.layout.incoming.displays.table')}
        </MenuItem>
      </TextField>
      {table && (
        <>
          <TextField
            disabled={disabled}
            label={t('blueprintVisual.layout.incoming.pageSize')}
            onChange={(event) =>
              change({ pageSize: Number(event.target.value) })
            }
            select
            size="small"
            value={incoming.pageSize ?? ''}
          >
            {pageSizes.map((size) => (
              <MenuItem key={size} value={size}>
                {size}
              </MenuItem>
            ))}
          </TextField>
          <FormControlLabel
            control={
              <Checkbox
                checked={incoming.editable}
                disabled={disabled}
                onChange={(event) => change({ editable: event.target.checked })}
                size="small"
              />
            }
            label={t('blueprintVisual.layout.incoming.editable')}
          />
          <Stack spacing={1}>
            <Typography variant="subtitle2">
              {t('blueprintVisual.layout.incoming.columns')}
            </Typography>
            <Typography color="textSecondary" variant="body2">
              {t('blueprintVisual.layout.incoming.columnsHelper')}
            </Typography>
            <FieldListViewEditor
              disabled={disabled}
              fields={incoming.columns}
              onFieldsChange={(columns) => change({ tableColumns: columns })}
              options={columnOptions}
              yamlPath={[...yamlPath, layoutKeys.columns]}
            />
          </Stack>
        </>
      )}
    </Stack>
  );
};

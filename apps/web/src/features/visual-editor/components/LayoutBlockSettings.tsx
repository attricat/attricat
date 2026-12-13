import {
  Alert,
  Checkbox,
  FormControlLabel,
  MenuItem,
  Stack,
  TextField,
  Typography,
} from '@mui/material';
import type { ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import { recordHeadingComponentId } from '../../views/components/blocks/RecordHeadingDefinition';
import { DEFAULT_GRID_COLUMNS, MAX_GRID_COLUMNS } from '../../views/constants';
import { viewBlockTypes } from '../../views/schemas';
import { setBlockSettings } from '../layoutEdits';
import { fieldDisplays } from '../layoutBlocks';
import type { LayoutBlock } from '../layoutModel';
import { CommitTextField } from './CommitTextField';
import { IncomingListSettings } from './IncomingListSettings';
import { useLayoutEditor } from './layoutEditorContext';

/** The display control value of a field that uses none. */
const defaultDisplay = '';
/** The columns value of a grid that sets none. */
const defaultColumns = '';

/** Columns a grid can set. */
const gridColumnChoices = Array.from(
  { length: MAX_GRID_COLUMNS },
  (_, index) => index + 1,
);

/** The settings of a block that has any, shown when it is selected. */
export const BlockSettings = ({
  block,
  isRoot = false,
}: {
  block: LayoutBlock;
  isRoot?: boolean;
}) => {
  const { t } = useTranslation();
  const { attributes, definition, disabled, onChange } = useLayoutEditor();
  const change = (settings: Parameters<typeof setBlockSettings>[2]) =>
    onChange(setBlockSettings(definition, block.path, settings));
  const attribute =
    block.field === undefined ? undefined : attributes.get(block.field);
  const settings: ReactNode[] = [];
  const displays =
    block.type === viewBlockTypes.field && attribute
      ? fieldDisplays[attribute.kind]
      : undefined;
  // A component the menu does not offer was set in YAML and stays there.
  if (
    displays &&
    (block.component === undefined ||
      Object.values(displays.controls).includes(block.component))
  )
    settings.push(
      <TextField
        disabled={disabled}
        key="display"
        label={t('blueprintVisual.layout.display')}
        onChange={(event) => change({ component: event.target.value || null })}
        select
        size="small"
        // The default choice has an empty value, which still shows.
        slotProps={{
          inputLabel: { shrink: true },
          select: { displayEmpty: true },
        }}
        value={block.component ?? defaultDisplay}
      >
        <MenuItem value={defaultDisplay}>
          {t(`blueprintVisual.layout.displays.${displays.default}`)}
        </MenuItem>
        {Object.entries(displays.controls).map(([name, id]) => (
          <MenuItem key={id} value={id}>
            {t(`blueprintVisual.layout.displays.${name}`)}
          </MenuItem>
        ))}
      </TextField>,
    );
  if (
    block.type === viewBlockTypes.heading ||
    block.type === viewBlockTypes.text
  )
    settings.push(
      <CommitTextField
        disabled={disabled}
        key="text"
        label={t('blueprintVisual.layout.text')}
        multiline={block.type === viewBlockTypes.text}
        onCommit={(text) => change({ text })}
        size="small"
        value={block.text ?? ''}
      />,
    );
  if (block.type === viewBlockTypes.incomingRelationshipList)
    settings.push(
      <CommitTextField
        disabled={disabled}
        key="label"
        label={t('blueprintVisual.layout.label')}
        onCommit={(label) => change({ label })}
        // The list's heading cannot be empty.
        validate={(label) =>
          label.trim() ? undefined : t('blueprintVisual.layout.labelRequired')
        }
        size="small"
        value={block.label ?? ''}
      />,
      <IncomingListSettings block={block} key="incoming" />,
    );
  if (block.type === viewBlockTypes.grid)
    settings.push(
      <TextField
        disabled={disabled}
        key="columns"
        label={t('blueprintVisual.layout.columns')}
        onChange={(event) =>
          change({
            columns:
              event.target.value === defaultColumns
                ? null
                : Number(event.target.value),
          })
        }
        select
        size="small"
        // The default choice has an empty value, which still shows.
        slotProps={{
          inputLabel: { shrink: true },
          select: { displayEmpty: true },
        }}
        value={block.columns ?? defaultColumns}
      >
        <MenuItem value={defaultColumns}>
          {t('blueprintVisual.layout.defaultColumns', {
            count: DEFAULT_GRID_COLUMNS,
          })}
        </MenuItem>
        {gridColumnChoices.map((count) => (
          <MenuItem key={count} value={count}>
            {count}
          </MenuItem>
        ))}
      </TextField>,
    );
  if (
    block.type === viewBlockTypes.stack &&
    !isRoot &&
    (block.component === undefined ||
      block.component === recordHeadingComponentId)
  )
    settings.push(
      <FormControlLabel
        control={
          <Checkbox
            checked={block.component === recordHeadingComponentId}
            disabled={disabled}
            onChange={(event) =>
              change({
                component: event.target.checked
                  ? recordHeadingComponentId
                  : null,
              })
            }
            size="small"
          />
        }
        key="heading"
        label={t('blueprintVisual.layout.recordHeading')}
      />,
    );
  if (block.otherKeys.length > 0)
    settings.push(
      <Alert key="yaml" severity="info">
        {t('blueprintVisual.settings.advancedKeys', {
          keys: block.otherKeys.join(', '),
        })}
      </Alert>,
    );
  if (settings.length === 0)
    return (
      <Typography color="textSecondary" variant="body2">
        {t('blueprintVisual.layout.noSettings')}
      </Typography>
    );
  return <Stack spacing={2}>{settings}</Stack>;
};

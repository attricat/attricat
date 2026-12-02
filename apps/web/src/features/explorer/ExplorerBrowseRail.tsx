import {
  Box,
  IconButton,
  List,
  ListItem,
  ListItemButton,
  ListItemText,
  MenuItem,
  Paper,
  TextField,
  Tooltip,
} from '@mui/material';
import { PanelLeftCloseIcon, PanelLeftOpenIcon } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { type RelationshipTreeFacetChildrenRequest } from '../records/api';
import { attributeLabel } from '../records/recordDisplay';
import type { BrowseByField } from './browseBy';
import { browseRailWidth, resultsTableHeight } from './constants';
import type { BrowseBy } from './search';
import { LabeledIconButton } from '../../components/LabeledIconButton';
import { BrowseTree } from './ExplorerBrowseTree';

type Props = {
  blueprint: string;
  /** Labels the blueprint's own tree in the field picker. */
  blueprintName: string;
  contextId: string | undefined;
  /** The field Show opens the rail on. */
  defaultField: BrowseByField | undefined;
  field: BrowseByField | undefined;
  fields: BrowseByField[];
  query: string | undefined;
  selectedIds: string[];
  version: number | undefined;
  onFieldChange: (browseBy: BrowseBy) => void;
  onSelect: (selectedIds: string[]) => void;
};

/**
 * Lists the targets of one relationship field, as a tree when the target
 * blueprint has a hierarchy. Choosing a target filters the results to records
 * assigned to it or, in a tree, to any of its descendants.
 */
export const ExplorerBrowseRail = ({
  blueprint,
  blueprintName,
  contextId,
  defaultField,
  field,
  fields,
  query,
  selectedIds,
  version,
  onFieldChange,
  onSelect,
}: Props) => {
  const { t } = useTranslation();
  if (!fields.length || !defaultField) return null;
  if (!field) {
    return (
      <Box sx={{ flexShrink: 0, mt: 3 }}>
        <Tooltip placement="right" title={t('explorer.browse.show')}>
          <IconButton
            aria-label={t('explorer.browse.show')}
            onClick={() => onFieldChange(defaultField.attribute.code)}
          >
            <PanelLeftOpenIcon />
          </IconButton>
        </Tooltip>
      </Box>
    );
  }
  const label = (candidate: BrowseByField) =>
    candidate.ownTree ? blueprintName : attributeLabel(candidate.attribute);
  const fieldLabel = label(field);
  const request: Omit<RelationshipTreeFacetChildrenRequest, 'cursor'> = {
    blueprint: {
      code: blueprint,
      ...(version === undefined ? {} : { version }),
    },
    ...(query ? { query } : {}),
    ...(field.ownTree
      ? {}
      : { source_relationship_field: field.attribute.code }),
    ...(field.hierarchyField ? { hierarchy_field: field.hierarchyField } : {}),
    context_id: contextId ?? '',
  };
  const selected = new Set(selectedIds);

  return (
    <Paper
      aria-label={t('explorer.browse.label', { field: fieldLabel })}
      component="aside"
      sx={{
        display: 'flex',
        flexDirection: 'column',
        flexShrink: 0,
        height: resultsTableHeight.md,
        mt: 3,
        width: browseRailWidth,
      }}
    >
      <Box
        sx={{
          alignItems: 'center',
          borderBottom: 1,
          borderColor: 'divider',
          display: 'flex',
          gap: 1,
          p: 1,
        }}
      >
        <TextField
          fullWidth
          label={t('explorer.browse.by')}
          onChange={(event) => onFieldChange(event.target.value)}
          select
          value={field.attribute.code}
        >
          {fields.map((candidate) => (
            <MenuItem
              key={candidate.attribute.code}
              value={candidate.attribute.code}
            >
              {label(candidate)}
            </MenuItem>
          ))}
        </TextField>
        <LabeledIconButton
          label={t('explorer.browse.hide')}

          onClick={() => onFieldChange(false)}
        >
          <PanelLeftCloseIcon />
        </LabeledIconButton>
      </Box>
      <Box sx={{ flexGrow: 1, overflowY: 'auto', p: 1 }}>
        <List dense disablePadding>
          <ListItem disablePadding>
            <ListItemButton
              aria-current={selected.size === 0 || undefined}
              onClick={() => onSelect([])}
              selected={selected.size === 0}
              sx={{ borderRadius: 1 }}
            >
              <ListItemText primary={t('explorer.browse.all')} />
            </ListItemButton>
          </ListItem>
        </List>
        {contextId !== undefined && (
          <BrowseTree
            // A new field, search or context starts with a collapsed tree.
            key={JSON.stringify(request)}
            onSelect={onSelect}
            request={request}
            selected={selected}
          />
        )}
      </Box>
    </Paper>
  );
};

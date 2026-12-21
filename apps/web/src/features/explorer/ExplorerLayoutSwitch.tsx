import {
  Box,
  MenuItem,
  TextField,
  ToggleButton,
  ToggleButtonGroup,
} from '@mui/material';
import { KanbanIcon, TableIcon } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { compactIconSize } from '../../components/iconSizes';
import type { BoardGroupField } from './boardGrouping';
import { boardGroupSelectWidth } from './constants';
import { resultsLayouts, type ResultsLayout } from './resultsLayout';

/**
 * Switches a blueprint's results between the table and a board, and picks
 * the field the board groups by when there is more than one.
 */
export const ExplorerLayoutSwitch = ({
  field,
  fields,
  layout,
  onChange,
}: {
  /** The field the board groups by. */
  field: BoardGroupField;
  fields: readonly BoardGroupField[];
  layout: ResultsLayout;
  onChange: (layout: ResultsLayout, groupBy: string) => void;
}) => {
  const { t } = useTranslation();
  return (
    <Box
      sx={{
        alignItems: 'center',
        display: 'flex',
        flexWrap: 'wrap',
        gap: 1.5,
        mb: 1.5,
      }}
    >
      <ToggleButtonGroup
        aria-label={t('explorer.board.layout')}
        exclusive
        onChange={(_, next: ResultsLayout | null) => {
          // Choosing the selected button again keeps it.
          if (next !== null) onChange(next, field.code);
        }}
        size="small"
        value={layout}
      >
        <ToggleButton value={resultsLayouts.table}>
          <TableIcon aria-hidden size={compactIconSize} />
          <Box component="span" sx={{ ml: 1 }}>
            {t('explorer.board.table')}
          </Box>
        </ToggleButton>
        <ToggleButton value={resultsLayouts.board}>
          <KanbanIcon aria-hidden size={compactIconSize} />
          <Box component="span" sx={{ ml: 1 }}>
            {t('explorer.board.board')}
          </Box>
        </ToggleButton>
      </ToggleButtonGroup>
      {layout === resultsLayouts.board && fields.length > 1 && (
        <TextField
          label={t('explorer.board.groupBy')}
          onChange={(event) => onChange(layout, event.target.value)}
          select
          size="small"
          sx={{ width: boardGroupSelectWidth }}
          value={field.code}
        >
          {fields.map((option) => (
            <MenuItem key={option.code} value={option.code}>
              {option.label}
            </MenuItem>
          ))}
        </TextField>
      )}
    </Box>
  );
};

import { RestrictToVerticalAxis } from '@dnd-kit/abstract/modifiers';
import { move } from '@dnd-kit/helpers';
import { DragDropProvider } from '@dnd-kit/react';
import { useSortable } from '@dnd-kit/react/sortable';
import { Box, IconButton, Menu, Stack, Typography } from '@mui/material';
import {
  ArrowDownIcon,
  ArrowUpIcon,
  EllipsisIcon,
  GripVerticalIcon,
  Trash2Icon,
} from 'lucide-react';
import { useMemo, useState, type ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import { ActionMenuItem } from '../../../components/ActionMenuItem';
import { SeeInYamlMenuItem } from './SeeInYamlChip';
import type { DefinitionPath } from './showInYamlContext';
import { compactIconSize } from '../../../components/iconSizes';
import { LabeledIconButton } from '../../../components/LabeledIconButton';
import { dragAnnouncementPlugins } from '../../../components/dragAccessibility';

/** One item of a `SortableList`. */
export type SortableListItem = {
  /** A stable identity for dragging, unique in the list. */
  id: string;
  label: string;
  /** A second line, such as a code or a path. */
  secondary?: string;
  /** What is shown after the label, such as a chip. */
  adornment?: ReactNode;
  /** Settings shown below the label. */
  details?: ReactNode;
};

/** Rows are dragged up and down only. */
const verticalOnly = [RestrictToVerticalAxis];

const SortableRow = ({
  count,
  disabled,
  index,
  item,
  onMove,
  onRemove,
  removable,
  yamlPath,
}: {
  count: number;
  disabled: boolean;
  index: number;
  item: SortableListItem;
  onMove: (to: number) => void;
  onRemove: () => void;
  removable: boolean;
  /** Where the item is in the definition, to show it in YAML. */
  yamlPath?: DefinitionPath;
}) => {
  const { t } = useTranslation();
  const { handleRef, isDragSource, ref } = useSortable({
    disabled,
    id: item.id,
    index,
  });
  const [menuAnchor, setMenuAnchor] = useState<HTMLElement | null>(null);
  const closeMenu = () => setMenuAnchor(null);
  return (
    <Box
      component="li"
      ref={ref}
      sx={{
        bgcolor: 'background.paper',
        border: 1,
        borderColor: 'divider',
        borderRadius: 1,
        boxShadow: isDragSource ? 3 : 0,
        // Shadows barely show on dark paper, so outline the lifted row too.
        outline: (theme) =>
          isDragSource ? `1px solid ${theme.palette.divider}` : 'none',
        listStyle: 'none',
        position: 'relative',
        zIndex: isDragSource ? 1 : undefined,
      }}
    >
      <Stack
        direction="row"
        spacing={1}
        sx={{ alignItems: 'center', minHeight: 48, pl: 0.5, pr: 1 }}
      >
        <IconButton
          aria-label={t('blueprintVisual.list.drag', { item: item.label })}
          disabled={disabled}
          ref={handleRef}
          size="small"
          sx={{
            cursor: isDragSource ? 'grabbing' : 'grab',
            touchAction: 'none',
          }}
        >
          <GripVerticalIcon aria-hidden size={compactIconSize} />
        </IconButton>
        <Box sx={{ flexGrow: 1, minWidth: 0, py: 0.75 }}>
          <Typography noWrap sx={{ fontWeight: 'fontWeightBold' }}>
            {item.label}
          </Typography>
          {item.secondary && (
            <Typography
              color="textSecondary"
              component="div"
              noWrap
              variant="caption"
            >
              {item.secondary}
            </Typography>
          )}
        </Box>
        {item.adornment}
        <LabeledIconButton
          aria-haspopup="menu"
          disabled={disabled}
          label={t('blueprintVisual.list.actions', { item: item.label })}
          onClick={(event) => setMenuAnchor(event.currentTarget)}
          size="small"
        >
          <EllipsisIcon aria-hidden size={compactIconSize} />
        </LabeledIconButton>
        <Menu
          anchorEl={menuAnchor}
          onClose={closeMenu}
          open={Boolean(menuAnchor)}
        >
          <ActionMenuItem
            disabled={index === 0}
            icon={ArrowUpIcon}
            onClick={() => {
              closeMenu();
              onMove(index - 1);
            }}
          >
            {t('blueprintVisual.attributes.moveUp')}
          </ActionMenuItem>
          <ActionMenuItem
            disabled={index === count - 1}
            icon={ArrowDownIcon}
            onClick={() => {
              closeMenu();
              onMove(index + 1);
            }}
          >
            {t('blueprintVisual.attributes.moveDown')}
          </ActionMenuItem>
          {yamlPath && (
            <SeeInYamlMenuItem onClose={closeMenu} path={yamlPath} />
          )}
          <ActionMenuItem
            disabled={!removable}
            icon={Trash2Icon}
            onClick={() => {
              closeMenu();
              onRemove();
            }}
            tone="destructive"
          >
            {t('blueprintVisual.attributes.remove')}
          </ActionMenuItem>
        </Menu>
      </Stack>
      {item.details && (
        <Box sx={{ borderTop: 1, borderColor: 'divider', px: 2, py: 1.5 }}>
          {item.details}
        </Box>
      )}
    </Box>
  );
};

/**
 * An ordered list the Views tab edits, such as table columns: drag a row
 * by its handle, or move and remove it from its menu.
 */
export const SortableList = ({
  disabled,
  items,
  label,
  onMove,
  onRemove,
  removable = true,
  yamlPath,
}: {
  disabled: boolean;
  items: readonly SortableListItem[];
  /** The list's accessible name. */
  label: string;
  onMove: (from: number, to: number) => void;
  onRemove: (index: number) => void;
  /** Whether its rows can be removed, such as when one must stay. */
  removable?: boolean;
  /** Where the list is in the definition, so each row can be shown in YAML. */
  yamlPath?: DefinitionPath;
}) => {
  const { t } = useTranslation();
  const ids = items.map(({ id }) => id);
  // Callers build `items` on every render. The plugins follow what the rows
  // say instead, so a drop does not replace them mid-announcement.
  const announced = JSON.stringify(items.map(({ id, label }) => [id, label]));
  const plugins = useMemo(() => {
    const labels = new Map<string, string>(JSON.parse(announced));
    return dragAnnouncementPlugins({
      count: labels.size,
      describe: (id) => ({ item: labels.get(id) ?? id }),
      messages: {
        cancel: 'blueprintVisual.list.dragCancel',
        end: 'blueprintVisual.list.dragEnd',
        instructions: 'blueprintVisual.drag.instructions',
        over: 'blueprintVisual.list.dragOver',
        start: 'blueprintVisual.list.dragStart',
      },
      t,
    });
  }, [announced, t]);
  return (
    <DragDropProvider
      modifiers={verticalOnly}
      onDragEnd={(event) => {
        if (event.canceled) return;
        const order = move(ids, event);
        const moved = String(event.operation.source?.id);
        const from = ids.indexOf(moved);
        const to = order.indexOf(moved);
        if (from >= 0 && to >= 0 && from !== to) onMove(from, to);
      }}
      plugins={plugins}
    >
      <Stack aria-label={label} component="ul" spacing={1} sx={{ m: 0, p: 0 }}>
        {items.map((item, index) => (
          <SortableRow
            count={items.length}
            disabled={disabled}
            index={index}
            item={item}
            key={item.id}
            onMove={(to) => onMove(index, to)}
            yamlPath={yamlPath && [...yamlPath, index]}
            onRemove={() => onRemove(index)}
            removable={removable}
          />
        ))}
      </Stack>
    </DragDropProvider>
  );
};

import { CollisionPriority } from '@dnd-kit/abstract';
import { useDroppable } from '@dnd-kit/react';
import { useSortable } from '@dnd-kit/react/sortable';
import {
  Box,
  IconButton,
  Paper,
  Stack,
  TextField,
  Tooltip,
  Typography,
  MenuItem,
  type Theme,
} from '@mui/material';
import { memo, useEffect, useRef, type ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import {
  ArrowDownIcon,
  ArrowUpIcon,
  GripVerticalIcon,
  Trash2Icon,
} from 'lucide-react';
import {
  exploreNavigationSectionMaxLength,
  navigationRolesWidth,
  navigationSectionNameMaxWidth,
} from './constants';
import {
  ungroupedSectionKey,
  type NavigationDraftSection,
  type NavigationRow,
  dragTypes,
  sortableSectionId,
} from './navigationDraft';

/** Edits a shortcut row asks for, naming itself by section and row key. */
export type RowActionHandlers = {
  change: (sectionKey: string, row: NavigationRow) => void;
  move: (rowKey: string, direction: -1 | 1) => void;
  remove: (sectionKey: string, rowKey: string) => void;
};

/** An icon-only action with its name as tooltip and accessible label. */
const ActionButton = ({
  disabled,
  icon,
  label,
  onClick,
  tooltip,
}: {
  disabled: boolean;
  icon: ReactNode;
  /** Names the action and what it acts on, for assistive technology. */
  label: string;
  onClick: () => void;
  tooltip: string;
}) => (
  <Tooltip title={tooltip}>
    {/* A disabled button fires no events, so the tooltip needs a wrapper. */}
    <span>
      <IconButton
        aria-label={label}
        disabled={disabled}
        onClick={onClick}
        size="small"
      >
        {icon}
      </IconButton>
    </span>
  </Tooltip>
);

/** The drag handle of a shortcut or section. */
const DragHandle = ({
  disabled,
  dragging,
  handleRef,
  label,
}: {
  disabled: boolean;
  dragging: boolean;
  handleRef: (element: Element | null) => void;
  label: string;
}) => (
  <IconButton
    aria-label={label}
    disabled={disabled}
    ref={handleRef}
    size="small"
    sx={{ cursor: dragging ? 'grabbing' : 'grab', touchAction: 'none' }}
  >
    <GripVerticalIcon />
  </IconButton>
);

/** Lifts a dragged row or section above the others. */
const draggingSx = (dragging: boolean) => ({
  boxShadow: dragging ? 3 : undefined,
  // Shadows barely show on dark paper, so outline the lifted item too.
  outline: (theme: Theme) =>
    dragging ? `1px solid ${theme.palette.divider}` : 'none',
  zIndex: dragging ? 1 : undefined,
});

/**
 * Every prop is stable unless this row's own data changes, so editing one of
 * many shortcuts re-renders only that row.
 */
type ShortcutRowProps = {
  actions: RowActionHandlers;
  canMoveDown: boolean;
  canMoveUp: boolean;
  disabled: boolean;
  index: number;
  /** The blueprint's name, or its code once it is no longer published. */
  label: string;
  roleCodes: readonly string[];
  row: NavigationRow;
  sectionKey: string;
};

export const ShortcutRow = memo(function ShortcutRow({
  actions,
  canMoveDown,
  canMoveUp,
  disabled,
  index,
  label,
  roleCodes,
  row,
  sectionKey,
}: ShortcutRowProps) {
  const { t } = useTranslation();
  const { handleRef, isDragSource, ref } = useSortable({
    accept: dragTypes.shortcut,
    disabled,
    group: sectionKey,
    id: row.rowKey,
    index,
    type: dragTypes.shortcut,
  });
  return (
    <Box
      ref={ref}
      sx={{
        alignItems: 'center',
        bgcolor: 'background.paper',
        display: 'flex',
        flexWrap: 'wrap',
        gap: 1,
        px: 1,
        py: 0.5,
        '& + &': { borderTop: 1, borderColor: 'divider' },
        ...draggingSx(isDragSource),
      }}
    >
      <DragHandle
        disabled={disabled}
        dragging={isDragSource}
        handleRef={handleRef}
        label={t('workspace.dragShortcut', { shortcut: label })}
      />
      <Box sx={{ flex: 1, minWidth: 0 }}>
        <Typography noWrap variant="body2">
          {label}
        </Typography>
        <Typography color="textSecondary" noWrap variant="caption">
          {row.blueprint_code}
        </Typography>
      </Box>
      <TextField
        disabled={disabled}
        onChange={(event) => {
          const { value } = event.target as { value: unknown };
          actions.change(sectionKey, {
            ...row,
            visible_to_role_codes: Array.isArray(value)
              ? value.map(String)
              : String(value).split(','),
          });
        }}
        select
        size="small"
        slotProps={{
          select: {
            // Every row has one; a visible label on each would crowd them.
            SelectDisplayProps: {
              'aria-label': t('workspace.navigationVisibleRoles'),
            },
            displayEmpty: true,
            multiple: true,
            renderValue: (selected) =>
              (selected as string[]).length > 0
                ? (selected as string[]).join(', ')
                : t('workspace.navigationAllRoles'),
          },
        }}
        value={row.visible_to_role_codes}
        sx={{ width: { xs: '100%', sm: navigationRolesWidth } }}
      >
        {/* Saved codes stay selectable before roles load, or after a
            role is deleted. */}
        {[...new Set([...roleCodes, ...row.visible_to_role_codes])].map(
          (code) => (
            <MenuItem key={code} value={code}>
              {code}
            </MenuItem>
          ),
        )}
      </TextField>
      <Stack direction="row">
        <ActionButton
          disabled={disabled || !canMoveUp}
          icon={<ArrowUpIcon />}
          label={t('workspace.moveShortcutUp', { shortcut: label })}
          onClick={() => actions.move(row.rowKey, -1)}
          tooltip={t('workspace.moveUp')}
        />
        <ActionButton
          disabled={disabled || !canMoveDown}
          icon={<ArrowDownIcon />}
          label={t('workspace.moveShortcutDown', { shortcut: label })}
          onClick={() => actions.move(row.rowKey, 1)}
          tooltip={t('workspace.moveDown')}
        />
        <ActionButton
          disabled={disabled}
          icon={<Trash2Icon />}
          label={t('workspace.removeShortcut', { shortcut: label })}
          onClick={() => actions.remove(sectionKey, row.rowKey)}
          tooltip={t('workspace.remove')}
        />
      </Stack>
    </Box>
  );
});

/** Where shortcuts can be dropped, even while the section is empty. */
export const ShortcutDropZone = ({
  children,
  empty,
  sectionKey,
}: {
  children: ReactNode;
  empty: boolean;
  sectionKey: string;
}) => {
  const { t } = useTranslation();
  const { isDropTarget, ref } = useDroppable({
    accept: dragTypes.shortcut,
    collisionPriority: CollisionPriority.Low,
    id: sectionKey,
    type: dragTypes.section,
  });
  return (
    <Box
      ref={ref}
      sx={{
        outline: 1,
        outlineColor: isDropTarget ? 'primary.main' : 'transparent',
        outlineStyle: 'dashed',
        minHeight: (theme) => theme.spacing(6),
      }}
    >
      {children}
      {empty && (
        <Typography
          color="textSecondary"
          sx={{ px: 2, py: 1.5 }}
          variant="body2"
        >
          {sectionKey === ungroupedSectionKey
            ? t('workspace.navigationUngroupedEmpty')
            : t('workspace.navigationSectionEmpty')}
        </Typography>
      )}
    </Box>
  );
};

type NamedSectionProps = {
  /** Whether the name field takes focus, as for a section just added. */
  focusName: boolean;
  children: ReactNode;
  count: number;
  disabled: boolean;
  index: number;
  onMove: (direction: -1 | 1) => void;
  onRemove: () => void;
  onRename: (name: string) => void;
  problem: string | undefined;
  section: NavigationDraftSection;
};

export const NamedSection = ({
  focusName,
  children,
  count,
  disabled,
  index,
  onMove,
  onRemove,
  onRename,
  problem,
  section,
}: NamedSectionProps) => {
  const { t } = useTranslation();
  const { handleRef, isDragSource, ref } = useSortable({
    accept: dragTypes.section,
    disabled,
    id: sortableSectionId(section.key),
    index,
    type: dragTypes.section,
  });
  const name = section.name ?? '';
  const nameRef = useRef<HTMLInputElement>(null);
  useEffect(() => {
    if (!focusName) return;
    // A new section comes after every shortcut, often far below the fold.
    nameRef.current?.scrollIntoView({ block: 'center' });
    nameRef.current?.focus({ preventScroll: true });
  }, [focusName]);
  const label = name.trim() || t('workspace.navigationUnnamedSection');
  return (
    <Paper ref={ref} sx={draggingSx(isDragSource)} variant="outlined">
      <Box
        sx={{
          alignItems: 'flex-start',
          borderBottom: 1,
          borderColor: 'divider',
          display: 'flex',
          gap: 1,
          px: 1,
          py: 1,
        }}
      >
        <DragHandle
          disabled={disabled}
          dragging={isDragSource}
          handleRef={handleRef}
          label={t('workspace.dragSection', { section: label })}
        />
        <TextField
          inputRef={nameRef}
          disabled={disabled}
          error={problem !== undefined}
          helperText={problem}
          label={t('workspace.navigationSectionName')}
          onChange={(event) => onRename(event.target.value)}
          size="small"
          slotProps={{
            htmlInput: { maxLength: exploreNavigationSectionMaxLength },
          }}
          value={name}
          sx={{ flex: 1, maxWidth: navigationSectionNameMaxWidth }}
        />
        <Stack direction="row" sx={{ ml: 'auto' }}>
          <ActionButton
            disabled={disabled || index === 0}
            icon={<ArrowUpIcon />}
            label={t('workspace.moveSectionUp', { section: label })}
            onClick={() => onMove(-1)}
            tooltip={t('workspace.moveUp')}
          />
          <ActionButton
            disabled={disabled || index === count - 1}
            icon={<ArrowDownIcon />}
            label={t('workspace.moveSectionDown', { section: label })}
            onClick={() => onMove(1)}
            tooltip={t('workspace.moveDown')}
          />
          <ActionButton
            disabled={disabled}
            icon={<Trash2Icon />}
            label={t('workspace.removeSection', { section: label })}
            onClick={onRemove}
            tooltip={t('workspace.removeSectionHint')}
          />
        </Stack>
      </Box>
      {children}
    </Paper>
  );
};

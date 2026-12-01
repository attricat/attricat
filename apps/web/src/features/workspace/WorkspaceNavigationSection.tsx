import { RestrictToVerticalAxis } from '@dnd-kit/abstract/modifiers';
import { CollisionPriority } from '@dnd-kit/abstract';
import { move } from '@dnd-kit/helpers';
import { DragDropProvider, useDroppable } from '@dnd-kit/react';
import { useSortable } from '@dnd-kit/react/sortable';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import {
  Alert,
  Box,
  Button,
  IconButton,
  Paper,
  Stack,
  TextField,
  Tooltip,
  Typography,
  MenuItem,
  type Theme,
} from '@mui/material';
import {
  memo,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from 'react';
import { useTranslation } from 'react-i18next';
import {
  ArrowDownIcon,
  ArrowUpIcon,
  FolderPlusIcon,
  GripVerticalIcon,
  PlusIcon,
  Trash2Icon,
} from 'lucide-react';
import { listExploreNavigation, updateExploreNavigation } from './api';
import {
  exploreNavigationSectionMaxLength,
  navigationRolesWidth,
  navigationSectionNameMaxWidth,
} from './constants';
import { AddShortcutDialog } from './AddShortcutDialog';
import { workspaceQueryKeys } from './queryKeys';
import { lexiconText } from '../lexicon/lexicon';
import { ApiErrorAlert } from '../../components/ApiErrorAlert';
import { roleListOptions } from './queryOptions';
import { recordBlueprintsOptions } from '../records/queryOptions';
import { randomUuid } from '../../components/randomUuid';
import { UnsavedChangesGuard } from '../drafts/UnsavedChangesGuard';
import { useBeforeUnloadWarning } from '../drafts/useBeforeUnloadWarning';
import { sortablePlugins } from '../../components/sortableAccessibility';
import {
  addSection,
  canMoveRow,
  moveRow,
  navigationDraftConfiguration,
  navigationDraftFromConfiguration,
  removeSection,
  rowKeysBySection,
  sectionProblemsByKey,
  sectionProblems,
  splitDraftSections,
  swapped,
  ungroupedSectionKey,
  withRowKeysBySection,
  type NavigationDraftSection,
  type NavigationRow,
} from './navigationDraft';

/** What dnd-kit drags: a shortcut, or a whole named section. */
const dragTypes = { shortcut: 'shortcut', section: 'section' } as const;

/**
 * A named section's sortable ID. Its key already names the zone its
 * shortcuts drop into, and dnd-kit needs every ID to be unique.
 */
const sortableSectionId = (key: string) => `sortable-section:${key}`;

/** Edits a shortcut row asks for, naming itself by section and row key. */
type RowActionHandlers = {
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

const ShortcutRow = memo(function ShortcutRow({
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
const ShortcutDropZone = ({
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

const NamedSection = ({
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

export const WorkspaceNavigationSection = ({
  canManage,
}: {
  canManage: boolean;
}) => {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const navigation = useQuery({
    queryKey: workspaceQueryKeys.exploreNavigation(),
    queryFn: listExploreNavigation,
    enabled: canManage,
  });
  const roles = useQuery({
    ...roleListOptions(),
    enabled: canManage,
  });
  const blueprints = useQuery({
    ...recordBlueprintsOptions(),
    enabled: canManage,
  });
  const [draft, setDraft] = useState<NavigationDraftSection[] | undefined>();
  // The section just added, whose name field takes focus.
  const [addedSectionKey, setAddedSectionKey] = useState<string>();
  const [addingShortcut, setAddingShortcut] = useState(false);
  // The arrangement before a drag, restored if it is cancelled.
  const beforeDrag = useRef<NavigationDraftSection[]>(undefined);
  // Saving sends the whole list, so it needs the saved shortcuts first.
  const loaded = navigation.data !== undefined;
  const savedSections = useMemo(
    () =>
      navigationDraftFromConfiguration(
        navigation.data ?? { explore_navigation: [], sections: [] },
      ),
    [navigation.data],
  );
  const sections = draft ?? savedSections;
  const { named: namedSections, ungrouped } = splitDraftSections(sections);
  const rows = sections.flatMap((section) => section.rows);
  const usedCodes = new Set(rows.map((row) => row.blueprint_code));
  const unusedBlueprints = (blueprints.data ?? []).filter(
    (blueprint) => !usedCodes.has(blueprint.code),
  );
  const shortcutLabel = (code: string) => {
    const name = blueprints.data?.find(
      (blueprint) => blueprint.code === code,
    )?.name;
    return name ? lexiconText(name) : code;
  };
  const roleCodes = useMemo(
    () => (roles.data ?? []).map((role) => role.code),
    [roles.data],
  );
  const sectionLabels = sections.map((section) =>
    section.name === null
      ? t('workspace.navigationUngrouped')
      : section.name.trim() || t('workspace.navigationUnnamedSection'),
  );
  const problems = sectionProblemsByKey(sections);
  const edit = useCallback(
    (update: (current: NavigationDraftSection[]) => NavigationDraftSection[]) =>
      setDraft((current) => update(current ?? savedSections)),
    [savedSections],
  );
  const rowActions = useMemo<RowActionHandlers>(() => {
    const inSection = (
      key: string,
      update: (rows: NavigationRow[]) => NavigationRow[],
    ) =>
      edit((current) =>
        current.map((section) =>
          section.key === key
            ? { ...section, rows: update(section.rows) }
            : section,
        ),
      );
    return {
      change: (sectionKey, changed) =>
        inSection(sectionKey, (current) =>
          current.map((row) => (row.rowKey === changed.rowKey ? changed : row)),
        ),
      move: (rowKey, direction) =>
        edit((current) => moveRow(current, rowKey, direction)),
      remove: (sectionKey, rowKey) =>
        inSection(sectionKey, (current) =>
          current.filter((row) => row.rowKey !== rowKey),
        ),
    };
  }, [edit]);
  const save = useMutation({
    mutationFn: updateExploreNavigation,
    onSuccess: (_, saved) => {
      queryClient.setQueryData(workspaceQueryKeys.exploreNavigation(), saved);
      void queryClient.invalidateQueries({
        queryKey: workspaceQueryKeys.exploreNavigation(),
      });
      void queryClient.invalidateQueries({
        queryKey: workspaceQueryKeys.sidebarExploreNavigation(),
      });
      setDraft(undefined);
    },
  });
  // Edited shortcuts are kept only in this page until saved.
  const unsaved = draft !== undefined;
  useBeforeUnloadWarning(unsaved);
  const disabled = save.isPending;
  // dnd-kit announces IDs in English by default; announce shortcut and
  // section names in the user's language instead. The plugins are rebuilt
  // only when a name changes, not on every move or role edit.
  const shortcutCount = sections.reduce(
    (count, section) => count + section.rows.length,
    0,
  );
  const dragLabelsKey = JSON.stringify([
    ...sections.map(
      (section, index) =>
        [sortableSectionId(section.key), sectionLabels[index]] as const,
    ),
    ...rows.map((row) => [row.rowKey, shortcutLabel(row.blueprint_code)]),
  ]);
  const plugins = useMemo(() => {
    const labels = new Map<string, string>(
      JSON.parse(dragLabelsKey) as [string, string][],
    );
    return sortablePlugins({
      count: shortcutCount,
      describe: (id) => ({ item: labels.get(id) ?? id }),
      messages: {
        cancel: 'workspace.navigationDragCancel',
        end: 'workspace.navigationDragEnd',
        instructions: 'workspace.navigationDragInstructions',
        over: 'workspace.navigationDragOver',
        start: 'workspace.navigationDragStart',
      },
      t,
    });
  }, [dragLabelsKey, shortcutCount, t]);

  if (!canManage)
    return (
      <Alert severity="error">{t('workspace.notAuthorizedNavigation')}</Alert>
    );

  const updateSection = (
    key: string,
    update: (section: NavigationDraftSection) => NavigationDraftSection,
  ) =>
    setDraft(
      sections.map((section) =>
        section.key === key ? update(section) : section,
      ),
    );
  const problemText = (key: string) => {
    const problem = problems.get(key);
    if (problem === sectionProblems.required)
      return t('workspace.navigationSectionRequired');
    if (problem === sectionProblems.duplicate)
      return t('workspace.navigationSectionDuplicate');
    return undefined;
  };
  const renderRows = (
    section: NavigationDraftSection,
    sectionIndex: number,
  ) => (
    <ShortcutDropZone
      empty={section.rows.length === 0}
      sectionKey={section.key}
    >
      {section.rows.map((row, index) => (
        <ShortcutRow
          actions={rowActions}
          canMoveDown={canMoveRow(sections, sectionIndex, index, 1)}
          canMoveUp={canMoveRow(sections, sectionIndex, index, -1)}
          disabled={disabled}
          index={index}
          key={row.rowKey}
          label={shortcutLabel(row.blueprint_code)}
          roleCodes={roleCodes}
          row={row}
          sectionKey={section.key}
        />
      ))}
    </ShortcutDropZone>
  );

  return (
    <Stack spacing={2} sx={{ mt: 3 }}>
      <Typography component="h2" variant="h6">
        {t('workspace.navigationTitle')}
      </Typography>
      <Typography color="textSecondary">
        {t('workspace.navigationDescription')}
      </Typography>
      <ApiErrorAlert
        error={navigation.error ?? roles.error ?? blueprints.error}
      />
      <DragDropProvider
        modifiers={[RestrictToVerticalAxis]}
        onDragStart={() => {
          beforeDrag.current = sections;
        }}
        onDragOver={(event) => {
          // Shortcuts move between sections as they are dragged.
          if (event.operation.source?.type !== dragTypes.shortcut) return;
          // Several moves can arrive before a render, so each builds on the
          // last; a move that changes nothing leaves the draft untouched.
          setDraft((draftBefore) => {
            const arranged = draftBefore ?? savedSections;
            const current = rowKeysBySection(arranged);
            const moved = move(current, event);
            return moved === current
              ? draftBefore
              : withRowKeysBySection(arranged, moved);
          });
        }}
        onDragEnd={(event) => {
          const before = beforeDrag.current;
          beforeDrag.current = undefined;
          if (event.canceled) {
            // Without earlier edits, the arrangement before was the saved one.
            if (before) setDraft(before === savedSections ? undefined : before);
            return;
          }
          if (event.operation.source?.type !== dragTypes.section) return;
          const keys = namedSections.map((section) =>
            sortableSectionId(section.key),
          );
          const order = move(keys, event);
          if (order === keys) return;
          const byKey = new Map(
            namedSections.map((section) => [
              sortableSectionId(section.key),
              section,
            ]),
          );
          setDraft([
            ...order.flatMap((key) => byKey.get(key) ?? []),
            ungrouped,
          ]);
        }}
        plugins={plugins}
      >
        {namedSections.map((section, index) => (
          <NamedSection
            focusName={section.key === addedSectionKey}
            count={namedSections.length}
            disabled={disabled}
            index={index}
            key={section.key}
            onMove={(direction) =>
              setDraft([
                ...swapped(namedSections, index, index + direction),
                ungrouped,
              ])
            }
            onRemove={() => setDraft(removeSection(sections, section.key))}
            onRename={(name) =>
              updateSection(section.key, (current) => ({ ...current, name }))
            }
            problem={problemText(section.key)}
            section={section}
          >
            {renderRows(section, index)}
          </NamedSection>
        ))}
        {/* Shortcuts outside any section follow the sections, as in the sidebar. */}
        <Paper variant="outlined">
          <Typography
            component="h3"
            sx={{ borderBottom: 1, borderColor: 'divider', px: 2, py: 1 }}
            variant="subtitle2"
          >
            {t('workspace.navigationUngrouped')}
          </Typography>
          {renderRows(ungrouped, namedSections.length)}
        </Paper>
      </DragDropProvider>
      <Stack
        direction="row"
        spacing={1}
        sx={{ flexWrap: 'wrap', alignItems: 'center' }}
        useFlexGap
      >
        <Button
          disabled={!loaded || disabled || unusedBlueprints.length === 0}
          onClick={() => setAddingShortcut(true)}
          startIcon={<PlusIcon />}
        >
          {t('workspace.addShortcut')}
        </Button>
        <Button
          disabled={!loaded || disabled}
          onClick={() => {
            const added = addSection(sections);
            setAddedSectionKey(added.key);
            setDraft(added.sections);
          }}
          startIcon={<FolderPlusIcon />}
        >
          {t('workspace.addSection')}
        </Button>
        <Button
          disabled={!loaded || disabled || problems.size > 0}
          onClick={() => save.mutate(navigationDraftConfiguration(sections))}
          variant="contained"
        >
          {t('workspace.saveNavigation')}
        </Button>
      </Stack>
      <ApiErrorAlert error={save.error} />
      {addingShortcut && (
        <AddShortcutDialog
          blueprints={unusedBlueprints}
          onAdd={(blueprintCode) => {
            updateSection(ungroupedSectionKey, (current) => ({
              ...current,
              rows: [
                ...current.rows,
                {
                  blueprint_code: blueprintCode,
                  rowKey: randomUuid(),
                  visible_to_role_codes: [],
                },
              ],
            }));
            setAddingShortcut(false);
          }}
          onClose={() => setAddingShortcut(false)}
        />
      )}
      {unsaved && !disabled && (
        <UnsavedChangesGuard
          description={t('workspace.unsavedNavigationDescription')}
          onDiscard={() => setDraft(undefined)}
          title={t('workspace.unsavedNavigationTitle')}
        />
      )}
    </Stack>
  );
};

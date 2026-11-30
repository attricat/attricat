import { RestrictToVerticalAxis } from '@dnd-kit/abstract/modifiers';
import { CollisionPriority } from '@dnd-kit/abstract';
import { move } from '@dnd-kit/helpers';
import { DragDropProvider, useDroppable } from '@dnd-kit/react';
import { useSortable } from '@dnd-kit/react/sortable';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import {
  Alert,
  Button,
  IconButton,
  Paper,
  Stack,
  TextField,
  Tooltip,
  Typography,
  MenuItem,
} from '@mui/material';
import {
  memo,
  useCallback,
  useDeferredValue,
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
  navigationSelectMinWidth,
} from './constants';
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
  moveRowToSection,
  navigationDraftConfiguration,
  navigationDraftFromConfiguration,
  removeSection,
  rowKeysBySection,
  sectionProblemsByKey,
  sectionProblems,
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

type Blueprint = { code: string; name: string };

/** A section as the per-shortcut section picker lists it. */
type SectionOption = { key: string; label: string };

/** Edits a shortcut row asks for, naming itself by section and row key. */
type RowActionHandlers = {
  change: (sectionKey: string, row: NavigationRow) => void;
  move: (sectionKey: string, index: number, direction: -1 | 1) => void;
  moveToSection: (rowKey: string, sectionKey: string) => void;
  remove: (sectionKey: string, rowKey: string) => void;
};

/** Buttons kept together on one line, level with the fields beside them. */
const RowActions = ({ children }: { children: ReactNode }) => (
  <Stack
    direction="row"
    spacing={1}
    sx={{ alignItems: 'center', minHeight: (theme) => theme.spacing(7) }}
  >
    {children}
  </Stack>
);

/**
 * Every prop is stable unless this row's own data changes, so editing one of
 * many shortcuts re-renders only that row.
 */
type ShortcutRowProps = {
  actions: RowActionHandlers;
  blueprints: readonly Blueprint[] | undefined;
  /** JSON list of the blueprint codes any shortcut uses, this one's included. */
  usedCodesKey: string;
  count: number;
  disabled: boolean;
  index: number;
  roleCodes: readonly string[];
  row: NavigationRow;
  sectionKey: string;
  /** JSON list of `[key, label]` for each section. */
  sectionOptionsKey: string;
};

const ShortcutRow = memo(function ShortcutRow({
  actions,
  blueprints,
  usedCodesKey,
  count,
  disabled,
  index,
  roleCodes,
  row,
  sectionKey,
  sectionOptionsKey,
}: ShortcutRowProps) {
  const { t } = useTranslation();
  const blueprintsInUse = useMemo(
    () => new Set(JSON.parse(usedCodesKey) as string[]),
    [usedCodesKey],
  );
  const sectionOptions = useMemo(
    () =>
      (JSON.parse(sectionOptionsKey) as [string, string][]).map(
        ([key, label]): SectionOption => ({ key, label }),
      ),
    [sectionOptionsKey],
  );
  const onChange = (changed: NavigationRow) =>
    actions.change(sectionKey, changed);
  const { handleRef, isDragSource, ref } = useSortable({
    accept: dragTypes.shortcut,
    disabled,
    group: sectionKey,
    id: row.rowKey,
    index,
    type: dragTypes.shortcut,
  });
  const blueprintName = blueprints?.find(
    (blueprint) => blueprint.code === row.blueprint_code,
  )?.name;
  const label = blueprintName ? lexiconText(blueprintName) : row.blueprint_code;
  return (
    <Paper
      ref={ref}
      sx={{
        boxShadow: isDragSource ? 3 : undefined,
        // Shadows barely show on dark paper, so outline the lifted row too.
        outline: (theme) =>
          isDragSource ? `1px solid ${theme.palette.divider}` : 'none',
        p: 2,
        zIndex: isDragSource ? 1 : undefined,
      }}
    >
      <Stack
        direction={{ xs: 'column', md: 'row' }}
        spacing={1.5}
        sx={{ alignItems: { md: 'flex-start' }, flexWrap: 'wrap' }}
        useFlexGap
      >
        <IconButton
          aria-label={t('workspace.dragShortcut', { shortcut: label })}
          disabled={disabled}
          ref={handleRef}
          size="small"
          sx={{
            alignSelf: 'flex-start',
            // Centred on the fields beside it.
            mt: { md: 1.5 },
            cursor: isDragSource ? 'grabbing' : 'grab',
            touchAction: 'none',
          }}
        >
          <GripVerticalIcon />
        </IconButton>
        <TextField
          disabled={disabled}
          label={t('workspace.navigationBlueprint')}
          onChange={(event) =>
            onChange({ ...row, blueprint_code: event.target.value })
          }
          select
          value={row.blueprint_code}
          sx={{ minWidth: navigationSelectMinWidth }}
        >
          {/* Until blueprints load, or once this one is unpublished,
              the saved code is still an option the field can show. */}
          {!blueprints?.some(
            (blueprint) => blueprint.code === row.blueprint_code,
          ) && (
            <MenuItem value={row.blueprint_code}>{row.blueprint_code}</MenuItem>
          )}
          {(blueprints ?? []).map((blueprint) => (
            <MenuItem
              disabled={
                blueprint.code !== row.blueprint_code &&
                blueprintsInUse.has(blueprint.code)
              }
              key={blueprint.code}
              value={blueprint.code}
            >
              {lexiconText(blueprint.name)} ({blueprint.code})
            </MenuItem>
          ))}
        </TextField>
        <TextField
          disabled={disabled}
          helperText={t('workspace.navigationEveryRole')}
          label={t('workspace.navigationVisibleRoles')}
          onChange={(event) => {
            const { value } = event.target as { value: unknown };
            onChange({
              ...row,
              visible_to_role_codes: Array.isArray(value)
                ? value.map(String)
                : String(value).split(','),
            });
          }}
          select
          slotProps={{
            select: {
              multiple: true,
              renderValue: (selected) => (selected as string[]).join(', '),
            },
          }}
          value={row.visible_to_role_codes}
          sx={{ minWidth: navigationSelectMinWidth }}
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
        {sectionOptions.length > 1 && (
          <TextField
            disabled={disabled}
            label={t('workspace.navigationSection')}
            onChange={(event) =>
              actions.moveToSection(row.rowKey, event.target.value)
            }
            select
            value={sectionKey}
            sx={{ minWidth: navigationSelectMinWidth }}
          >
            {sectionOptions.map((section) => (
              <MenuItem key={section.key} value={section.key}>
                {section.label}
              </MenuItem>
            ))}
          </TextField>
        )}
        <RowActions>
          <Button
            disabled={disabled}
            onClick={() => actions.remove(sectionKey, row.rowKey)}
            startIcon={<Trash2Icon />}
          >
            {t('workspace.remove')}
          </Button>
          <Button
            disabled={disabled || index === 0}
            onClick={() => actions.move(sectionKey, index, -1)}
            startIcon={<ArrowUpIcon />}
          >
            {t('workspace.moveUp')}
          </Button>
          <Button
            disabled={disabled || index === count - 1}
            onClick={() => actions.move(sectionKey, index, 1)}
            startIcon={<ArrowDownIcon />}
          >
            {t('workspace.moveDown')}
          </Button>
        </RowActions>
      </Stack>
    </Paper>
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
    <Stack
      ref={ref}
      spacing={1.5}
      sx={{
        border: 1,
        borderColor: isDropTarget ? 'primary.main' : 'transparent',
        borderRadius: 1,
        borderStyle: 'dashed',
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
    </Stack>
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
  return (
    <Paper
      ref={ref}
      sx={{
        boxShadow: isDragSource ? 3 : undefined,
        outline: (theme) =>
          isDragSource ? `1px solid ${theme.palette.divider}` : 'none',
        p: 2,
        zIndex: isDragSource ? 1 : undefined,
      }}
      variant="outlined"
    >
      <Stack spacing={1.5}>
        <Stack
          direction={{ xs: 'column', md: 'row' }}
          spacing={1.5}
          sx={{ alignItems: { md: 'flex-start' }, flexWrap: 'wrap' }}
          useFlexGap
        >
          <IconButton
            aria-label={t('workspace.dragSection', {
              section: name.trim() || t('workspace.navigationUnnamedSection'),
            })}
            disabled={disabled}
            ref={handleRef}
            size="small"
            sx={{
              alignSelf: 'flex-start',
              mt: { md: 1.5 },
              cursor: isDragSource ? 'grabbing' : 'grab',
              touchAction: 'none',
            }}
          >
            <GripVerticalIcon />
          </IconButton>
          <TextField
            inputRef={nameRef}
            disabled={disabled}
            error={problem !== undefined}
            helperText={problem}
            label={t('workspace.navigationSectionName')}
            onChange={(event) => onRename(event.target.value)}
            slotProps={{
              htmlInput: { maxLength: exploreNavigationSectionMaxLength },
            }}
            value={name}
            sx={{ minWidth: navigationSelectMinWidth }}
          />
          <RowActions>
            <Tooltip title={t('workspace.removeSectionHint')}>
              <span>
                <Button
                  disabled={disabled}
                  onClick={onRemove}
                  startIcon={<Trash2Icon />}
                >
                  {t('workspace.removeSection')}
                </Button>
              </span>
            </Tooltip>
            <Button
              disabled={disabled || index === 0}
              onClick={() => onMove(-1)}
              startIcon={<ArrowUpIcon />}
            >
              {t('workspace.moveUp')}
            </Button>
            <Button
              disabled={disabled || index === count - 1}
              onClick={() => onMove(1)}
              startIcon={<ArrowDownIcon />}
            >
              {t('workspace.moveDown')}
            </Button>
          </RowActions>
        </Stack>
        {children}
      </Stack>
    </Paper>
  );
};

const swapped = <T,>(items: readonly T[], index: number, target: number) => {
  const next = [...items];
  [next[index], next[target]] = [next[target], next[index]];
  return next;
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
  const [ungrouped, ...namedSections] = sections;
  const rows = sections.flatMap((section) => section.rows);
  // Rows re-render only when what they show changes, so what every row
  // shares is passed as a string they compare by value.
  const usedCodes = rows.map((row) => row.blueprint_code);
  const usedCodesKey = JSON.stringify(usedCodes);
  const unusedBlueprint = blueprints.data?.find(
    (blueprint) => !usedCodes.includes(blueprint.code),
  );
  const roleCodes = useMemo(
    () => (roles.data ?? []).map((role) => role.code),
    [roles.data],
  );
  const sectionLabels = sections.map((section) =>
    section.name === null
      ? t('workspace.navigationUngrouped')
      : section.name.trim() || t('workspace.navigationUnnamedSection'),
  );
  const sectionOptionsKey = JSON.stringify(
    sections.map((section, index) => [section.key, sectionLabels[index]]),
  );
  // Typing a section name renames it in every row's picker; let the field
  // keep up and the rows follow.
  const deferredSectionOptionsKey = useDeferredValue(sectionOptionsKey);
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
      move: (sectionKey, index, direction) =>
        inSection(sectionKey, (current) =>
          swapped(current, index, index + direction),
        ),
      moveToSection: (rowKey, sectionKey) =>
        edit((current) => moveRowToSection(current, rowKey, sectionKey)),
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
    ...rows.map((row) => {
      const name = blueprints.data?.find(
        (blueprint) => blueprint.code === row.blueprint_code,
      )?.name;
      return [
        row.rowKey,
        name ? lexiconText(name) : row.blueprint_code,
      ] as const;
    }),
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
  const renderRows = (section: NavigationDraftSection) => (
    <ShortcutDropZone
      empty={section.rows.length === 0}
      sectionKey={section.key}
    >
      {section.rows.map((row, index) => (
        <ShortcutRow
          actions={rowActions}
          blueprints={blueprints.data}
          usedCodesKey={usedCodesKey}
          count={section.rows.length}
          disabled={disabled}
          index={index}
          key={row.rowKey}
          roleCodes={roleCodes}
          row={row}
          sectionKey={section.key}
          sectionOptionsKey={deferredSectionOptionsKey}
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
          const current = rowKeysBySection(sections);
          const moved = move(current, event);
          if (moved !== current)
            setDraft(withRowKeysBySection(sections, moved));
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
            ungrouped,
            ...order.flatMap((key) => byKey.get(key) ?? []),
          ]);
        }}
        plugins={plugins}
      >
        <Stack spacing={1.5}>
          <Typography component="h3" variant="subtitle1">
            {t('workspace.navigationUngrouped')}
          </Typography>
          {renderRows(ungrouped)}
        </Stack>
        {namedSections.map((section, index) => (
          <NamedSection
            focusName={section.key === addedSectionKey}
            count={namedSections.length}
            disabled={disabled}
            index={index}
            key={section.key}
            onMove={(direction) =>
              setDraft([
                ungrouped,
                ...swapped(namedSections, index, index + direction),
              ])
            }
            onRemove={() => setDraft(removeSection(sections, section.key))}
            onRename={(name) =>
              updateSection(section.key, (current) => ({ ...current, name }))
            }
            problem={problemText(section.key)}
            section={section}
          >
            {renderRows(section)}
          </NamedSection>
        ))}
      </DragDropProvider>
      <Stack
        direction="row"
        spacing={1}
        sx={{ flexWrap: 'wrap', alignItems: 'center' }}
        useFlexGap
      >
        <Button
          disabled={!loaded || disabled || !unusedBlueprint}
          onClick={() => {
            if (unusedBlueprint)
              updateSection(ungroupedSectionKey, (current) => ({
                ...current,
                rows: [
                  ...current.rows,
                  {
                    blueprint_code: unusedBlueprint.code,
                    rowKey: randomUuid(),
                    visible_to_role_codes: [],
                  },
                ],
              }));
          }}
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

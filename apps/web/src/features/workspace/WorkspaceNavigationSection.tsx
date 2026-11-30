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
import { useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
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
  navigationDraftEntries,
  navigationDraftFromEntries,
  removeSection,
  rowKeysBySection,
  sectionNameProblemsByKey,
  sectionNameProblems,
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

type ShortcutRowProps = {
  blueprints: readonly Blueprint[] | undefined;
  /** Blueprints other shortcuts already use. */
  blueprintsInUse: ReadonlySet<string>;
  count: number;
  disabled: boolean;
  index: number;
  onChange: (row: NavigationRow) => void;
  onMove: (direction: -1 | 1) => void;
  onMoveToSection: (sectionKey: string) => void;
  onRemove: () => void;
  roleCodes: readonly string[];
  row: NavigationRow;
  sectionKey: string;
  sections: readonly NavigationDraftSection[];
};

const ShortcutRow = ({
  blueprints,
  blueprintsInUse,
  count,
  disabled,
  index,
  onChange,
  onMove,
  onMoveToSection,
  onRemove,
  roleCodes,
  row,
  sectionKey,
  sections,
}: ShortcutRowProps) => {
  const { t } = useTranslation();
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
              disabled={blueprintsInUse.has(blueprint.code)}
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
        {sections.length > 1 && (
          <TextField
            disabled={disabled}
            label={t('workspace.navigationSection')}
            onChange={(event) => onMoveToSection(event.target.value)}
            select
            value={sectionKey}
            sx={{ minWidth: navigationSelectMinWidth }}
          >
            {sections.map((section) => (
              <MenuItem key={section.key} value={section.key}>
                {section.name === null
                  ? t('workspace.navigationUngrouped')
                  : section.name.trim() ||
                    t('workspace.navigationUnnamedSection')}
              </MenuItem>
            ))}
          </TextField>
        )}
        <RowActions>
          <Button
            disabled={disabled}
            onClick={onRemove}
            startIcon={<Trash2Icon />}
          >
            {t('workspace.remove')}
          </Button>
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
    </Paper>
  );
};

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
    if (focusName) nameRef.current?.focus();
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
    () => navigationDraftFromEntries(navigation.data ?? []),
    [navigation.data],
  );
  const sections = draft ?? savedSections;
  const [ungrouped, ...namedSections] = sections;
  const rows = sections.flatMap((section) => section.rows);
  const unusedBlueprint = blueprints.data?.find(
    (blueprint) => !rows.some((row) => row.blueprint_code === blueprint.code),
  );
  const problems = sectionNameProblemsByKey(sections);
  const save = useMutation({
    mutationFn: updateExploreNavigation,
    onSuccess: (_, savedEntries) => {
      queryClient.setQueryData(
        workspaceQueryKeys.exploreNavigation(),
        savedEntries,
      );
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
  // section names in the user's language instead.
  const plugins = useMemo(() => {
    const labels = new Map<string, string>([
      ...sections.map(
        (section) =>
          [
            sortableSectionId(section.key),
            section.name?.trim() || t('workspace.navigationUnnamedSection'),
          ] as const,
      ),
      ...sections.flatMap((section) =>
        section.rows.map((row) => {
          const name = blueprints.data?.find(
            (blueprint) => blueprint.code === row.blueprint_code,
          )?.name;
          return [
            row.rowKey,
            name ? lexiconText(name) : row.blueprint_code,
          ] as const;
        }),
      ),
    ]);
    return sortablePlugins({
      count: rows.length,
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
  }, [blueprints.data, rows.length, sections, t]);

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
    if (problem === sectionNameProblems.required)
      return t('workspace.navigationSectionRequired');
    if (problem === sectionNameProblems.duplicate)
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
          blueprints={blueprints.data}
          blueprintsInUse={
            new Set(
              rows
                .filter((other) => other.rowKey !== row.rowKey)
                .map((other) => other.blueprint_code),
            )
          }
          count={section.rows.length}
          disabled={disabled}
          index={index}
          key={row.rowKey}
          onChange={(changed) =>
            updateSection(section.key, (current) => ({
              ...current,
              rows: current.rows.map((candidate) =>
                candidate.rowKey === row.rowKey ? changed : candidate,
              ),
            }))
          }
          onMove={(direction) =>
            updateSection(section.key, (current) => ({
              ...current,
              rows: swapped(current.rows, index, index + direction),
            }))
          }
          onMoveToSection={(key) =>
            setDraft(moveRowToSection(sections, row.rowKey, key))
          }
          onRemove={() =>
            updateSection(section.key, (current) => ({
              ...current,
              rows: current.rows.filter(
                (candidate) => candidate.rowKey !== row.rowKey,
              ),
            }))
          }
          roleCodes={(roles.data ?? []).map((role) => role.code)}
          row={row}
          sectionKey={section.key}
          sections={sections}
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
          onClick={() => save.mutate(navigationDraftEntries(sections))}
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

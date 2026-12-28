import { RestrictToVerticalAxis } from '@dnd-kit/abstract/modifiers';
import { move } from '@dnd-kit/helpers';
import { DragDropProvider } from '@dnd-kit/react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { Alert, Button, Paper, Stack, Typography } from '@mui/material';
import { useCallback, useMemo, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { FolderPlusIcon, PlusIcon } from 'lucide-react';
import { listExploreNavigation, updateExploreNavigation } from './api';
import { AddShortcutDialog } from './AddShortcutDialog';
import { workspaceQueryKeys } from './queryKeys';
import { lexiconText } from '../lexicon/lexicon';
import { ApiErrorAlert } from '../../components/ApiErrorAlert';
import { roleListOptions } from './queryOptions';
import { recordBlueprintsOptions } from '../records/queryOptions';
import { randomUuid } from '../../components/randomUuid';
import { UnsavedChangesGuard } from '../drafts/UnsavedChangesGuard';
import { useBeforeUnloadWarning } from '../drafts/useBeforeUnloadWarning';
import { dragAnnouncementPlugins } from '../../components/dragAccessibility';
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
  dragTypes,
  sortableSectionId,
} from './navigationDraft';
import {
  type RowActionHandlers,
  ShortcutRow,
  ShortcutDropZone,
  NamedSection,
} from './WorkspaceNavigationParts';
import { offeredBlueprints } from '../blueprints/archivedBlueprints';
import { droppedOrder } from '../../components/droppedOrder';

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
  const unusedBlueprints = offeredBlueprints(blueprints.data ?? []).filter(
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
    return dragAnnouncementPlugins({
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
          const order = droppedOrder(keys, event);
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

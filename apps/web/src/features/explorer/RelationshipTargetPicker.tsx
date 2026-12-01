import {
  Box,
  Chip,
  Stack,
  ToggleButton,
  ToggleButtonGroup,
  Typography,
} from '@mui/material';
import { useId, useRef, useState } from 'react';
import {
  maximumAllMatchSelections,
  relationshipMatches,
  relationshipPickerModes,
  type RelationshipMatch,
} from '../records/constants';
import {
  RelationshipTargetSearchRow,
  TargetBlueprintSelect,
} from '../records/components/RelationshipTargetSearch';
import { relationshipPickerExplorerHref } from '../records/relationshipPickerHref';
import { useTranslation } from 'react-i18next';
import { EmptyState } from '../../components/EmptyState';
import { NextPageButton } from '../../components/LoadMoreButton';
import { RecordIcon } from '../../components/systemIcons';
import { useRelationshipSelectionLabels } from '../records/components/useRelationshipSelectionLabels';
import {
  scrollRelationshipPickerToTop,
  useRecentlyPreviewedRecords,
} from '../records/components/useRecentlyPreviewedRecords';
import {
  RelationshipTargetList,
  RelationshipTargetOption,
} from '../records/components/RelationshipTargetOption';
import { useRelationshipTargets } from '../records/components/useRelationshipTargets';
import { ApiErrorAlert } from '../../components/ApiErrorAlert';
import { LoadingState } from '../../components/LoadingState';

type Props = {
  /** Names a target blueprint in the switcher between several. */
  blueprintName?: (code: string) => string;
  /** How several selected records match; shown with `onMatchChange`. */
  match?: RelationshipMatch;
  /** Offers the choice between any and all once several are selected. */
  onMatchChange?: (match: RelationshipMatch) => void;
  onSelectedIdsChange: (ids: string[]) => void;
  selectedIds: string[];
  /** The blueprints whose records can be chosen; a switcher picks among several. */
  targetBlueprints: readonly string[];
};

export const RelationshipTargetPicker = ({
  blueprintName = (code) => code,
  match = relationshipMatches.any,
  onMatchChange,
  onSelectedIdsChange,
  selectedIds,
  targetBlueprints,
}: Props) => {
  const { t } = useTranslation();
  const [query, setQuery] = useState('');
  const [targetBlueprint, setTargetBlueprint] = useState(targetBlueprints[0]);
  const pickerContentRoot = useRef<HTMLDivElement>(null);
  const optionName = useId();
  const matchLabelId = useId();
  const addIds = (ids: readonly string[]) => {
    const added = ids.filter((id) => !selectedIds.includes(id));
    if (added.length > 0) onSelectedIdsChange([...selectedIds, ...added]);
    scrollRelationshipPickerToTop(pickerContentRoot.current);
  };
  const { isPreviewed, markPreviewed, pickerToken, previewHref } =
    useRecentlyPreviewedRecords(
      (id) => addIds([id]),
      // Records chosen in an Explorer tab this picker opened join the filter.
      addIds,
    );
  const { options, targetLabel, targets } = useRelationshipTargets(
    targetBlueprint,
    query,
    true,
  );
  const selectedLabels = useRelationshipSelectionLabels(selectedIds);
  const explorerHref = targetBlueprint
    ? relationshipPickerExplorerHref({
        blueprint: targetBlueprint,
        mode: relationshipPickerModes.filter,
        token: pickerToken,
      })
    : undefined;
  const toggle = (id: string) =>
    onSelectedIdsChange(
      selectedIds.includes(id)
        ? selectedIds.filter((selectedId) => selectedId !== id)
        : [...selectedIds, id],
    );

  return (
    <Stack ref={pickerContentRoot} spacing={1.5}>
      <TargetBlueprintSelect
        blueprintName={blueprintName}
        onChange={setTargetBlueprint}
        targets={targetBlueprints}
        value={targetBlueprint}
      />
      <RelationshipTargetSearchRow
        explorerHref={explorerHref}
        onQueryChange={setQuery}
        query={query}
      />
      {selectedIds.length > 0 && (
        <Box sx={{ display: 'flex', flexWrap: 'wrap', gap: 0.5 }}>
          {selectedIds.map((id) => (
            <Chip
              color="primary"
              key={id}
              label={selectedLabels.get(id) ?? id}
              onDelete={() => toggle(id)}
              size="small"
              variant="outlined"
            />
          ))}
        </Box>
      )}
      {onMatchChange && selectedIds.length > 1 && (
        <Stack direction="row" spacing={1} sx={{ alignItems: 'center' }}>
          <Typography color="textSecondary" id={matchLabelId} variant="body2">
            {t('explorer.relationshipMatchLabel')}
          </Typography>
          <ToggleButtonGroup
            aria-labelledby={matchLabelId}
            exclusive
            onChange={(_, next: RelationshipMatch | null) => {
              // Choosing the selected button again keeps it.
              if (next !== null) onMatchChange(next);
            }}
            size="small"
            value={match}
          >
            <ToggleButton value={relationshipMatches.any}>
              {t('explorer.relationshipMatchAny')}
            </ToggleButton>
            <ToggleButton
              disabled={selectedIds.length > maximumAllMatchSelections}
              value={relationshipMatches.all}
            >
              {t('explorer.relationshipMatchAll')}
            </ToggleButton>
          </ToggleButtonGroup>
          {selectedIds.length > maximumAllMatchSelections && (
            <Typography color="textSecondary" variant="body2">
              {t('explorer.relationshipMatchAllLimit', {
                count: maximumAllMatchSelections,
              })}
            </Typography>
          )}
        </Stack>
      )}
      <RelationshipTargetList
        isSingle={false}
        label={t('records.relationshipOptions')}
      >
        {options.map((target) => (
          <RelationshipTargetOption
            isSample={target.is_sample === true}
            isSingle={false}
            key={target.id}
            label={targetLabel(target)}
            name={optionName}
            onPreview={() => markPreviewed(target.id)}
            onSelect={() => toggle(target.id)}
            previewHref={previewHref(target.id)}
            previewed={isPreviewed(target.id)}
            selected={selectedIds.includes(target.id)}
          />
        ))}
      </RelationshipTargetList>
      {!targets.isPending && !targets.isError && options.length === 0 && (
        <EmptyState
          icon={RecordIcon}
          title={t('records.noRelationshipOptions')}
        />
      )}
      <NextPageButton query={targets} />
      {targets.isPending && (
        <LoadingState>{t('records.loadingOptions')}</LoadingState>
      )}
      <ApiErrorAlert error={targets.error} />
    </Stack>
  );
};

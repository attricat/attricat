import { useQueryClient } from '@tanstack/react-query';
import {
  Autocomplete,
  Box,
  Chip,
  CircularProgress,
  Divider,
  ListSubheader,
  MenuItem,
  Stack,
  TextField,
  Typography,
} from '@mui/material';
import { PlusIcon } from 'lucide-react';
import { useState, type MouseEvent, type ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import { FieldHint } from '../../../components/FieldHint';
import { NewTabIcon } from '../../../components/NewTabIcon';
import { RouterChip } from '../../../components/RouterLink';
import {
  smallChipIconSize,
  smallIconSize,
} from '../../../components/iconSizes';
import { RelationshipPickerIcon } from '../../../components/systemIcons';
import { useDebouncedValue } from '../../../components/useDebouncedValue';
import { useToast } from '../../../components/useToast';
import {
  MAX_RELATIONSHIP_SEARCH_BLUEPRINTS,
  RELATIONSHIP_AUTOCOMPLETE_DEBOUNCE_MS,
  relationshipPickerModes,
} from '../constants';
import { linkedRecordChipSx, relatedRecordLinkProps } from '../linkedRecord';
import { recordQueryKeys } from '../queryKeys';
import { relationshipPickerExplorerHref } from '../relationshipPickerHref';
import type { RecordSearchFilter } from '../schemas';
import type { RelationshipTargetFilter } from './relationshipScope';
import { useRecentlyPreviewedRecords } from './useRecentlyPreviewedRecords';
import { useRelationshipTargetSearch } from './useRelationshipTargetSearch';

const optionKinds = {
  record: 'record',
  create: 'create',
  browse: 'browse',
} as const;

type RecordOption = {
  kind: typeof optionKinds.record;
  id: string;
  label: string;
  blueprint?: string;
  isSample?: boolean;
};
type Option =
  | RecordOption
  | { kind: typeof optionKinds.create; blueprint: string; query: string }
  | { kind: typeof optionKinds.browse; blueprint: string };

const isRecordOption = (option: Option): option is RecordOption =>
  option.kind === optionKinds.record;

/** Groups the create and browse options apart from any blueprint's records. */
const actionGroup = '';
/** Keeps a blueprint's name readable in the select beside the search. */
const scopeSelectMinWidth = 160;

/**
 * Picks the records a relationship links to by typing part of their label.
 * Several targets show as chips, which remove them. After the matches come
 * options to create a record from what was typed, when the person may, and
 * to choose in an Explorer tab, which sends its selection back here. A
 * relationship to a few blueprints searches each of them; one to more has
 * the person pick the blueprint to search.
 */
export const RelationshipAutocomplete = ({
  blueprintName,
  compact,
  disabled,
  error,
  helperText,
  label,
  labels,
  linkToRecords = false,
  multiple,
  onChange,
  onCreate,
  previewAction,
  previewDetails,
  required,
  targetFilters,
  targetValueFilters,
  targets,
  value,
}: {
  /** Names a target blueprint; shown when there are several. */
  blueprintName: (code: string) => string;
  compact: boolean;
  disabled: boolean;
  error?: string;
  helperText?: string;
  label: string;
  /** Labels of the selected records, as far as they are known. */
  labels: ReadonlyMap<string, string>;
  /** Each chip opens its record in a new tab. */
  linkToRecords?: boolean;
  /** Links several records, shown as chips. */
  multiple: boolean;
  /** Takes the selected record IDs. */
  onChange: (ids: string[]) => void;
  /** Creates a target from the typed text; absent when not offered. */
  onCreate?: (blueprint: string, query: string) => void;
  /** Shown at the input's end, such as the related record preview toggle. */
  previewAction?: ReactNode;
  /** Shown below the input, such as the related record preview. */
  previewDetails?: ReactNode;
  required?: boolean;
  targetFilters?: readonly RelationshipTargetFilter[];
  targetValueFilters?: readonly RecordSearchFilter[];
  /** The blueprints whose records may be linked. */
  targets: readonly string[];
  /** The selected record IDs. */
  value: readonly string[];
}) => {
  const { t } = useTranslation();
  const { show } = useToast();
  const queryClient = useQueryClient();
  const [open, setOpen] = useState(false);
  const [typed, setTyped] = useState('');
  // Labels learnt from chosen options and Explorer tabs, before a lookup.
  const [learnt, setLearnt] = useState<ReadonlyMap<string, string>>(
    () => new Map(),
  );
  const [chosenScope, setScope] = useState<string>();
  const scoped = targets.length > MAX_RELATIONSHIP_SEARCH_BLUEPRINTS;
  const scope =
    chosenScope && targets.includes(chosenScope) ? chosenScope : targets[0];
  const searched = scoped ? (scope ? [scope] : []) : targets;
  const several = searched.length > 1;
  // While closed a single input shows the selection's label, not a search.
  const query = useDebouncedValue(
    open ? typed : '',
    RELATIONSHIP_AUTOCOMPLETE_DEBOUNCE_MS,
  );
  const { isFetching, matches } = useRelationshipTargetSearch(
    searched,
    query,
    open,
    targetFilters,
    targetValueFilters,
  );
  const learn = (entries: Iterable<readonly [string, string]>) =>
    setLearnt((current) => new Map([...current, ...entries]));
  const { pickerToken } = useRecentlyPreviewedRecords(
    undefined,
    // Records chosen in an Explorer tab this field opened.
    (ids, returnedLabels) => {
      learn(Object.entries(returnedLabels));
      // The tab may have created records the searches have not seen.
      void queryClient.invalidateQueries({
        queryKey: recordQueryKeys.relationshipTargetMatchesAll(),
      });
      onChange(multiple ? [...new Set([...value, ...ids])] : ids.slice(0, 1));
    },
  );
  const labelOf = (id: string) => learnt.get(id) ?? labels.get(id) ?? id;
  const selected: RecordOption[] = value.map((id) => ({
    kind: optionKinds.record,
    id,
    label: labelOf(id),
  }));
  const text = typed.trim();
  const offered: Option[] = [
    ...matches.map((match): Option => ({ kind: optionKinds.record, ...match })),
    ...(onCreate && text
      ? searched.map((blueprint): Option => ({
          kind: optionKinds.create,
          blueprint,
          query: text,
        }))
      : []),
    ...searched.map((blueprint): Option => ({
      kind: optionKinds.browse,
      blueprint,
    })),
  ];
  const optionText = (option: Option) => {
    if (isRecordOption(option)) return option.label;
    const blueprint = blueprintName(option.blueprint);
    if (option.kind === optionKinds.create)
      return several
        ? t('records.quickCreate.createNamedIn', {
            query: option.query,
            blueprint,
          })
        : t('records.quickCreate.createNamedEllipsis', {
            query: option.query,
          });
    return several
      ? t('records.quickCreate.browseIn', { blueprint })
      : t('records.quickCreate.browse');
  };
  const browse = (blueprint: string) => {
    // The tab sends its selection back to this window, so it keeps the opener.
    const tab = window.open(
      relationshipPickerExplorerHref({
        blueprint,
        mode: multiple
          ? relationshipPickerModes.many
          : relationshipPickerModes.one,
        targetFilters,
        targetValueFilters,
        token: pickerToken,
      }),
      '_blank',
    );
    if (!tab)
      show({ message: t('records.explorerTabBlocked'), severity: 'warning' });
  };
  const choose = (option: Option) => {
    if (option.kind === optionKinds.create)
      onCreate?.(option.blueprint, option.query);
    else if (option.kind === optionKinds.browse) browse(option.blueprint);
  };
  const chipSx = {
    maxWidth: '100%',
    minWidth: compact ? 0 : undefined,
    // A table cell keeps its chips small.
    ...(!compact && linkedRecordChipSx),
  };
  const chip = (option: RecordOption, itemProps: object, key: number) => {
    const onDelete = disabled
      ? undefined
      : (event: MouseEvent) => {
          // The delete icon of a linked chip sits inside the link.
          event.preventDefault();
          onChange(value.filter((id) => id !== option.id));
        };
    return linkToRecords ? (
      <RouterChip
        {...itemProps}
        clickable
        icon={<NewTabIcon size={smallChipIconSize} />}
        key={key}
        label={option.label}
        onDelete={onDelete}
        params={{ recordId: option.id }}
        size="small"
        sx={chipSx}
        to="/records/$recordId"
        {...relatedRecordLinkProps}
      />
    ) : (
      <Chip
        {...itemProps}
        key={key}
        label={option.label}
        onDelete={onDelete}
        size="small"
        sx={chipSx}
      />
    );
  };
  const groupList = (children: ReactNode) => (
    <Box component="ul" sx={{ p: 0 }}>
      {children}
    </Box>
  );

  const autocomplete = (
    <Autocomplete<Option, boolean, false, false>
      disabled={disabled}
      // The server searches; every offered option is a match.
      filterOptions={(all) => all}
      filterSelectedOptions={multiple}
      fullWidth
      getOptionKey={(option) =>
        isRecordOption(option)
          ? option.id
          : `${option.kind}:${option.blueprint}`
      }
      getOptionLabel={optionText}
      groupBy={
        several
          ? (option) =>
              isRecordOption(option) && option.blueprint
                ? blueprintName(option.blueprint)
                : actionGroup
          : undefined
      }
      inputValue={open || multiple ? typed : (selected[0]?.label ?? '')}
      isOptionEqualToValue={(option, current) =>
        isRecordOption(option) &&
        isRecordOption(current) &&
        option.id === current.id
      }
      limitTags={compact ? 1 : undefined}
      loading={isFetching}
      loadingText={t('records.loadingOptions')}
      multiple={multiple}
      noOptionsText={t('records.noRelationshipOptions')}
      onChange={(_event, next, _reason, details) => {
        if (Array.isArray(next)) {
          // Choosing an action runs it and keeps the selection.
          if (details && !isRecordOption(details.option)) {
            choose(details.option);
            return;
          }
          const records = next.filter(isRecordOption);
          learn(records.map((option) => [option.id, option.label] as const));
          onChange(records.map((option) => option.id));
        } else if (!next) onChange([]);
        else if (isRecordOption(next)) {
          learn([[next.id, next.label]]);
          onChange([next.id]);
        } else choose(next);
      }}
      onClose={() => {
        setOpen(false);
        // The next opening searches afresh.
        setTyped('');
      }}
      onInputChange={(_event, next, reason) => {
        // Selecting an option writes its label; only typing searches.
        if (reason === 'input' || reason === 'clear') setTyped(next);
      }}
      // Typing opens the list after reporting the text, so opening keeps it.
      onOpen={() => setOpen(true)}
      open={open}
      options={offered}
      renderGroup={(params) => (
        <li key={params.key}>
          {params.group === actionGroup ? (
            // Sets the actions apart from the last blueprint's records.
            <Divider component="div" />
          ) : (
            <ListSubheader component="div">{params.group}</ListSubheader>
          )}
          {groupList(params.children)}
        </li>
      )}
      renderInput={(params) => (
        <TextField
          {...params}
          error={Boolean(error)}
          helperText={
            error ?? (helperText && <FieldHint>{helperText}</FieldHint>)
          }
          label={label}
          required={required}
          size={compact ? 'small' : undefined}
          slotProps={{
            ...params.slotProps,
            input: {
              ...params.slotProps.input,
              endAdornment: (
                <>
                  {isFetching && open && (
                    <CircularProgress color="inherit" size={smallIconSize} />
                  )}
                  {previewAction}
                  {params.slotProps.input.endAdornment}
                </>
              ),
            },
          }}
        />
      )}
      renderOption={({ key, ...props }, option) => (
        <Box component="li" key={key} {...props}>
          {isRecordOption(option) ? (
            <Stack direction="row" sx={{ alignItems: 'center', gap: 1 }}>
              {option.label}
              {option.isSample && (
                <Chip color="info" label={t('records.sample')} size="small" />
              )}
            </Stack>
          ) : (
            <Stack direction="row" sx={{ alignItems: 'center', gap: 1 }}>
              {option.kind === optionKinds.create ? (
                <PlusIcon size={smallIconSize} />
              ) : (
                <RelationshipPickerIcon size={smallIconSize} />
              )}
              <Typography
                color={
                  option.kind === optionKinds.create
                    ? 'primary'
                    : 'textSecondary'
                }
                variant="body2"
              >
                {optionText(option)}
              </Typography>
            </Stack>
          )}
        </Box>
      )}
      renderValue={
        multiple
          ? (current, getItemProps) =>
              (current as Option[]).map((option, index) => {
                if (!isRecordOption(option)) return null;
                // The chip's own onDelete replaces the one these props carry.
                const { key, ...itemProps } = (
                  getItemProps as (args: { index: number }) => {
                    key: number;
                  }
                )({ index });
                return chip(option, itemProps, key);
              })
          : undefined
      }
      value={multiple ? selected : (selected[0] ?? null)}
    />
  );

  return (
    // The input, its preview and the blueprint choice read as one field.
    <Stack aria-label={label} role="group" sx={{ minWidth: 0 }}>
      {scoped ? (
        <Stack direction="row" spacing={1} sx={{ alignItems: 'flex-start' }}>
          <TextField
            disabled={disabled}
            label={t('records.relationshipTargetBlueprint')}
            onChange={(event) => setScope(event.target.value)}
            select
            size={compact ? 'small' : undefined}
            sx={{ flexShrink: 0, minWidth: scopeSelectMinWidth }}
            value={scope ?? ''}
          >
            {targets.map((code) => (
              <MenuItem key={code} value={code}>
                {blueprintName(code)}
              </MenuItem>
            ))}
          </TextField>
          {autocomplete}
        </Stack>
      ) : (
        autocomplete
      )}
      {previewDetails}
    </Stack>
  );
};

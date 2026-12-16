import { useQueryClient } from '@tanstack/react-query';
import {
  Autocomplete,
  Box,
  CircularProgress,
  InputAdornment,
  ListSubheader,
  Stack,
  TextField,
  type SxProps,
  type Theme,
} from '@mui/material';
import { useRef, useState, type ReactNode, type SyntheticEvent } from 'react';
import { useTranslation } from 'react-i18next';
import { FieldHint } from '../../../components/FieldHint';
import { smallIconSize } from '../../../components/iconSizes';
import { useDebouncedValue } from '../../../components/useDebouncedValue';
import { useToast } from '../../../components/useToast';
import {
  MAX_RELATIONSHIP_SEARCH_BLUEPRINTS,
  RELATIONSHIP_AUTOCOMPLETE_DEBOUNCE_MS,
  relationshipPickerModes,
} from '../constants';
import { recordQueryKeys } from '../queryKeys';
import { relationshipPickerExplorerHref } from '../relationshipPickerHref';
import type { RecordSearchFilter } from '../schemas';
import { RelationshipAutocompleteChip } from './RelationshipAutocompleteChip';
import { RelationshipAutocompleteOption } from './RelationshipAutocompleteOption';
import {
  isRecordOption,
  isScopeOption,
  optionKinds,
  recordAndActionOptions,
  relationshipOptionKey,
  scopeOptions,
  type ActionOption,
  type RecordOption,
  type RelationshipOption,
} from './relationshipAutocompleteOptions';
import { RelationshipBlueprintMenu } from './RelationshipBlueprintMenu';
import type { RelationshipTargetFilter } from './relationshipScope';
import { useRecentlyPreviewedRecords } from './useRecentlyPreviewedRecords';
import { useRelationshipTargetSearch } from './useRelationshipTargetSearch';
import { mayCreate, useCreatableBlueprints } from '../creatable';

/**
 * The list's groups that show no heading; any other is a blueprint's name,
 * which never starts with a control character.
 */
const unnamedGroups = {
  browse: '\u0000browse',
  records: '\u0000records',
  create: '\u0000create',
} as const;
const unnamedGroupValues: readonly string[] = Object.values(unnamedGroups);
const groupDivider = { borderTop: 1, borderTopColor: 'divider' } as const;
/** Lines set browsing apart from what follows and creating from the rest. */
const groupDividers: Record<string, SxProps<Theme>> = {
  [unnamedGroups.browse]: { '& + li': groupDivider },
  [unnamedGroups.create]: { 'li + &': groupDivider },
};
/** The narrowest the list of options gets below a narrow field, on a phone
 * and on a desktop. */
const optionsListMinWidth = 400;
const desktopOptionsListMinWidth = 560;
/** Keeps a press on an action in the input's box from reaching the input. */
const stopPropagation = (event: SyntheticEvent) => event.stopPropagation();

/**
 * Picks the records a relationship links to by typing part of their label.
 * Several targets show as chips, which remove them. Before the matches comes
 * an option to choose in an Explorer tab, which sends its selection back here,
 * and after them one to create a record from what was typed, when the person
 * may. A
 * relationship to a few blueprints searches each of them, and its actions
 * ask which blueprint they are for. One to more works in two steps in the
 * same list: it first offers the blueprints, then searches the chosen one,
 * under its name. Closing the list without a pick, clearing the selection,
 * or Backspace in the empty input goes back to the blueprints.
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
  startIcon,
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
  /** Shown before the input, such as an icon saying what it picks for. */
  startIcon?: ReactNode;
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
  // The blueprint searched when there are too many to search at once; kept
  // after a pick while the field has a selection.
  const [chosenScope, setScope] = useState<string>();
  // Clearing the selection, by the person or the form, clears the blueprint.
  const [hadSelection, setHadSelection] = useState(value.length > 0);
  if (hadSelection !== value.length > 0) {
    setHadSelection(value.length > 0);
    if (value.length === 0) setScope(undefined);
  }
  // Choosing a blueprint moves to its records instead of closing the list.
  const keepOpen = useRef(false);
  // An action waiting for the person to say which blueprint it is for.
  const [pending, setPending] = useState<{
    action: ActionOption;
    anchor: HTMLElement;
  } | null>(null);
  const anchor = useRef<HTMLDivElement>(null);
  const scoped = targets.length > MAX_RELATIONSHIP_SEARCH_BLUEPRINTS;
  const scope =
    scoped && chosenScope && targets.includes(chosenScope)
      ? chosenScope
      : undefined;
  // The first step lists the blueprints and searches none of them.
  const choosingScope = scoped && !scope;
  const searched = scoped ? (scope ? [scope] : []) : targets;
  const several = searched.length > 1;
  // Blueprints nobody fills in, such as a stock level, are not created here.
  const creatable = useCreatableBlueprints(searched, Boolean(onCreate));
  const createIn = searched.filter((code) => mayCreate(creatable, code));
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
  const labelOf = (id: string) => learnt.get(id) ?? labels.get(id) ?? id;
  const { pickerToken } = useRecentlyPreviewedRecords(
    undefined,
    // Records chosen in an Explorer tab this field opened.
    (ids, returnedLabels) => {
      learn(Object.entries(returnedLabels));
      // The tab may have created records the searches have not seen.
      void queryClient.invalidateQueries({
        queryKey: recordQueryKeys.relationshipTargetMatchesAll(),
      });
      if (!multiple) {
        const [id] = ids;
        if (id === undefined) return;
        onChange([id]);
        show({
          message: t('records.explorerSelectionChosen', {
            record: returnedLabels[id] ?? labelOf(id),
          }),
          severity: 'success',
        });
        return;
      }
      const added = ids.filter((id) => !value.includes(id));
      onChange([...new Set([...value, ...ids])]);
      // Says what the Explorer tab changed, now that this tab is back.
      show(
        added.length > 0
          ? {
              message: t('records.explorerSelectionAdded', {
                count: added.length,
              }),
              severity: 'success',
            }
          : {
              message: t('records.explorerSelectionUnchanged'),
              severity: 'info',
            },
      );
    },
  );
  const selected: RecordOption[] = value.map((id) => ({
    kind: optionKinds.record,
    id,
    label: labelOf(id),
  }));
  const text = typed.trim();
  const offered: RelationshipOption[] = choosingScope
    ? scopeOptions(targets, blueprintName, text)
    : recordAndActionOptions({
        canBrowse: searched.length > 0,
        canCreate: Boolean(onCreate) && createIn.length > 0,
        matches,
        text,
      });
  const optionText = (option: RelationshipOption) => {
    if (isRecordOption(option)) return option.label;
    if (isScopeOption(option)) return blueprintName(option.blueprint);
    if (option.kind === optionKinds.create)
      return t('records.quickCreate.createNamedEllipsis', {
        query: option.query,
      });
    return t('records.quickCreate.browse');
  };
  const groupOf = (option: RelationshipOption) => {
    if (option.kind === optionKinds.browse) return unnamedGroups.browse;
    if (option.kind === optionKinds.create) return unnamedGroups.create;
    return (several || scoped) && isRecordOption(option) && option.blueprint
      ? blueprintName(option.blueprint)
      : unnamedGroups.records;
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
  const run = (action: ActionOption, blueprint: string) => {
    if (action.kind === optionKinds.create) onCreate?.(blueprint, action.query);
    else browse(blueprint);
  };
  // The blueprints an action can be for; one is chosen at once.
  const choicesFor = (action: ActionOption) =>
    action.kind === optionKinds.create ? createIn : searched;
  const chooseScope = (blueprint: string | undefined) => {
    setScope(blueprint);
    setTyped('');
  };
  const choose = (action: Exclude<RelationshipOption, RecordOption>) => {
    if (isScopeOption(action)) {
      keepOpen.current = true;
      chooseScope(action.blueprint);
      return;
    }
    const choices = choicesFor(action);
    if (choices.length > 1 && anchor.current)
      setPending({ action, anchor: anchor.current });
    else if (choices[0]) run(action, choices[0]);
  };
  const groupList = (children: ReactNode) => (
    <Box component="ul" sx={{ p: 0 }}>
      {children}
    </Box>
  );

  const autocomplete = (
    <Autocomplete<RelationshipOption, boolean, false, false>
      disabled={disabled}
      ref={anchor}
      // The server searches; every offered option is a match.
      filterOptions={(all) => all}
      filterSelectedOptions={multiple}
      fullWidth
      getOptionKey={relationshipOptionKey}
      getOptionLabel={optionText}
      groupBy={
        choosingScope ? () => t('records.quickCreate.whichBlueprint') : groupOf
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
      noOptionsText={
        choosingScope
          ? t('records.noRelationshipBlueprints')
          : t('records.noRelationshipOptions')
      }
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
      onClose={(_event, reason) => {
        if (keepOpen.current) {
          keepOpen.current = false;
          return;
        }
        setOpen(false);
        // The next opening searches afresh.
        setTyped('');
        // Closing without picking anything goes back to the blueprints.
        if (reason !== 'selectOption') setScope(undefined);
      }}
      onKeyDown={(event) => {
        // Backspace in the empty input goes back to the blueprints, once a
        // multiple field's chips, which it removes first, are gone.
        if (
          event.key === 'Backspace' &&
          scope &&
          open &&
          typed === '' &&
          (!multiple || value.length === 0)
        ) {
          event.preventDefault();
          (
            event as typeof event & { defaultMuiPrevented: boolean }
          ).defaultMuiPrevented = true;
          chooseScope(undefined);
        }
      }}
      onInputChange={(_event, next, reason) => {
        // Selecting an option writes its label; only typing searches.
        if (reason === 'input' || reason === 'clear') setTyped(next);
      }}
      // Typing opens the list after reporting the text, so opening keeps it.
      onOpen={() => setOpen(true)}
      open={open}
      options={offered}
      slotProps={{
        // Labels stay readable below a narrow field, such as a table cell.
        popper: {
          placement: 'bottom-start',
          sx: {
            minWidth: {
              xs: `min(${optionsListMinWidth}px, 100vw)`,
              md: desktopOptionsListMinWidth,
            },
          },
        },
      }}
      renderGroup={(params) => (
        <Box component="li" key={params.key} sx={groupDividers[params.group]}>
          {!unnamedGroupValues.includes(params.group) && (
            <ListSubheader component="div">{params.group}</ListSubheader>
          )}
          {groupList(params.children)}
        </Box>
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
              startAdornment: (
                <>
                  {startIcon && (
                    <InputAdornment position="start">
                      {startIcon}
                    </InputAdornment>
                  )}
                  {params.slotProps.input.startAdornment}
                </>
              ),
              endAdornment: (
                <>
                  {isFetching && open && (
                    <CircularProgress color="inherit" size={smallIconSize} />
                  )}
                  {previewAction && (
                    // The input's box focuses and selects the input on a
                    // press anywhere in it, which on a phone opens the
                    // keyboard; showing details is not typing.
                    <Box
                      component="span"
                      onClick={stopPropagation}
                      onMouseDown={stopPropagation}
                      sx={{ display: 'contents' }}
                    >
                      {previewAction}
                    </Box>
                  )}
                  {params.slotProps.input.endAdornment}
                </>
              ),
            },
          }}
        />
      )}
      renderOption={({ key, ...props }, option) => (
        <Box component="li" key={key} {...props}>
          <RelationshipAutocompleteOption
            option={option}
            text={optionText(option)}
          />
        </Box>
      )}
      renderValue={
        multiple
          ? (current, getItemProps) =>
              (current as RelationshipOption[]).map((option, index) => {
                if (!isRecordOption(option)) return null;
                // The chip's own onDelete replaces the one these props carry.
                const { key, ...itemProps } = (
                  getItemProps as (args: { index: number }) => {
                    key: number;
                  }
                )({ index });
                return (
                  <RelationshipAutocompleteChip
                    compact={compact}
                    itemProps={itemProps}
                    key={key}
                    label={option.label}
                    linkToRecord={linkToRecords}
                    onRemove={
                      disabled
                        ? undefined
                        : () => onChange(value.filter((id) => id !== option.id))
                    }
                    recordId={option.id}
                  />
                );
              })
          : undefined
      }
      value={multiple ? selected : (selected[0] ?? null)}
    />
  );

  return (
    // The input, its preview and the blueprint choice read as one field.
    <Stack aria-label={label} role="group" sx={{ minWidth: 0 }}>
      {autocomplete}
      {previewDetails}
      <RelationshipBlueprintMenu
        anchor={pending?.anchor}
        blueprintName={blueprintName}
        blueprints={pending ? choicesFor(pending.action) : []}
        onChoose={(blueprint) => {
          if (pending) run(pending.action, blueprint);
          setPending(null);
        }}
        onClose={() => setPending(null)}
      />
    </Stack>
  );
};

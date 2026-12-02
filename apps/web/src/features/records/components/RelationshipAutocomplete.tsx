import { useQueryClient } from '@tanstack/react-query';
import {
  Autocomplete,
  Box,
  Chip,
  CircularProgress,
  Divider,
  ListSubheader,
  Menu,
  MenuItem,
  Stack,
  TextField,
  Typography,
} from '@mui/material';
import { ChevronRightIcon, PlusIcon } from 'lucide-react';
import { useRef, useState, type MouseEvent, type ReactNode } from 'react';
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
import { mayCreate, useCreatableBlueprints } from '../creatable';

const optionKinds = {
  record: 'record',
  create: 'create',
  browse: 'browse',
  scope: 'scope',
} as const;

type RecordOption = {
  kind: typeof optionKinds.record;
  id: string;
  label: string;
  blueprint?: string;
  isSample?: boolean;
};
type ActionOption =
  | { kind: typeof optionKinds.create; query: string }
  | { kind: typeof optionKinds.browse };
/** A blueprint to search, the first of the two steps over many targets. */
type ScopeOption = { kind: typeof optionKinds.scope; blueprint: string };
type Option = RecordOption | ActionOption | ScopeOption;

const isRecordOption = (option: Option): option is RecordOption =>
  option.kind === optionKinds.record;

const isScopeOption = (option: Option): option is ScopeOption =>
  option.kind === optionKinds.scope;

/** Groups the create and browse options apart from any blueprint's records. */
const actionGroup = '';
/** The narrowest the list of options gets below a narrow field, on a phone
 * and on a desktop. */
const optionsListMinWidth = 400;
const desktopOptionsListMinWidth = 560;

/**
 * Picks the records a relationship links to by typing part of their label.
 * Several targets show as chips, which remove them. After the matches come
 * options to create a record from what was typed, when the person may, and
 * to choose in an Explorer tab, which sends its selection back here. A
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
  const scopeOptions = targets
    .filter((code) =>
      blueprintName(code)
        .toLocaleLowerCase()
        .includes(text.toLocaleLowerCase()),
    )
    .map((blueprint): Option => ({ kind: optionKinds.scope, blueprint }));
  const offered: Option[] = choosingScope
    ? scopeOptions
    : [
        ...matches.map((match): Option => ({
          kind: optionKinds.record,
          ...match,
        })),
        ...(onCreate && text && createIn.length > 0
          ? [{ kind: optionKinds.create, query: text } satisfies Option]
          : []),
        ...(searched.length > 0
          ? [{ kind: optionKinds.browse } satisfies Option]
          : []),
      ];
  const optionText = (option: Option) => {
    if (isRecordOption(option)) return option.label;
    if (isScopeOption(option)) return blueprintName(option.blueprint);
    if (option.kind === optionKinds.create)
      return t('records.quickCreate.createNamedEllipsis', {
        query: option.query,
      });
    return t('records.quickCreate.browse');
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
  const choose = (action: Exclude<Option, RecordOption>) => {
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
      ref={anchor}
      // The server searches; every offered option is a match.
      filterOptions={(all) => all}
      filterSelectedOptions={multiple}
      fullWidth
      getOptionKey={(option) =>
        isRecordOption(option)
          ? option.id
          : isScopeOption(option)
            ? `${option.kind}:${option.blueprint}`
            : option.kind
      }
      getOptionLabel={optionText}
      groupBy={
        choosingScope
          ? () => t('records.quickCreate.whichBlueprint')
          : several || scoped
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
          {isScopeOption(option) ? (
            // The chevron says choosing it leads on to that blueprint's records.
            <Stack
              direction="row"
              sx={{ alignItems: 'center', gap: 1, width: '100%' }}
            >
              <Box component="span" sx={{ flex: 1, minWidth: 0 }}>
                {optionText(option)}
              </Box>
              <Box
                component="span"
                sx={{ color: 'text.secondary', display: 'flex' }}
              >
                <ChevronRightIcon aria-hidden size={smallIconSize} />
              </Box>
            </Stack>
          ) : isRecordOption(option) ? (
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
      {autocomplete}
      {previewDetails}
      <Menu
        anchorEl={pending?.anchor}
        onClose={() => setPending(null)}
        open={Boolean(pending)}
        slotProps={{
          list: {
            'aria-label': t('records.quickCreate.whichBlueprint'),
            subheader: (
              <ListSubheader component="div">
                {t('records.quickCreate.whichBlueprint')}
              </ListSubheader>
            ),
          },
        }}
      >
        {(pending ? choicesFor(pending.action) : []).map((blueprint) => (
          <MenuItem
            key={blueprint}
            onClick={() => {
              if (pending) run(pending.action, blueprint);
              setPending(null);
            }}
          >
            {blueprintName(blueprint)}
          </MenuItem>
        ))}
      </Menu>
    </Stack>
  );
};

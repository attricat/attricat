import {
  Autocomplete,
  Box,
  CircularProgress,
  IconButton,
  Tooltip,
  Stack,
  TextField,
  Typography,
} from '@mui/material';
import { PlusIcon } from 'lucide-react';
import { useState, type ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import { FieldHint } from '../../../components/FieldHint';
import { smallIconSize } from '../../../components/iconSizes';
import { RelationshipPickerIcon } from '../../../components/systemIcons';
import { useDebouncedValue } from '../../../components/useDebouncedValue';
import { RELATIONSHIP_AUTOCOMPLETE_DEBOUNCE_MS } from '../constants';
import type { RecordSearchFilter } from '../schemas';
import type { RelationshipTargetFilter } from './relationshipScope';
import { useRelationshipTargets } from './useRelationshipTargets';

const optionKinds = {
  record: 'record',
  create: 'create',
  browse: 'browse',
} as const;

type Option =
  | { kind: typeof optionKinds.record; id: string; label: string }
  | { kind: typeof optionKinds.create; query: string }
  | { kind: typeof optionKinds.browse };

/**
 * Picks the one record a relationship to a single blueprint links to by
 * typing part of its label. The last options create a record from what was
 * typed, when the person may, and open the full picker.
 */
export const RelationshipAutocomplete = ({
  browseLabel,
  compact,
  disabled,
  error,
  helperText,
  label,
  onBrowse,
  onChange,
  onCreate,
  previewAction,
  previewDetails,
  required,
  selectedLabel,
  targetBlueprint,
  targetFilters,
  targetValueFilters,
  value,
}: {
  /** Names the button that opens the picker, for this field. */
  browseLabel: string;
  compact: boolean;
  disabled: boolean;
  error?: string;
  helperText?: string;
  label: string;
  /** Opens the relationship picker dialog. */
  onBrowse: () => void;
  /** The selected record's ID, or '' when cleared. */
  onChange: (id: string) => void;
  /** Creates a target from the typed text; absent when not offered. */
  onCreate?: (query: string) => void;
  /** Shown at the input's end, such as the related record preview toggle. */
  previewAction?: ReactNode;
  /** Shown below the input, such as the related record preview. */
  previewDetails?: ReactNode;
  required?: boolean;
  selectedLabel: string | undefined;
  targetBlueprint: string;
  targetFilters?: readonly RelationshipTargetFilter[];
  targetValueFilters?: readonly RecordSearchFilter[];
  /** The selected record's ID, or ''. */
  value: string;
}) => {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const [typed, setTyped] = useState('');
  // While closed the input shows the selection's label, not a search.
  const query = useDebouncedValue(
    open ? typed : '',
    RELATIONSHIP_AUTOCOMPLETE_DEBOUNCE_MS,
  );
  const { options, targetLabel, targets } = useRelationshipTargets(
    targetBlueprint,
    query,
    open,
    targetFilters,
    targetValueFilters,
  );
  const selected: Option | null = value
    ? { kind: optionKinds.record, id: value, label: selectedLabel ?? value }
    : null;
  const recordOptions: Option[] = options.map((target) => ({
    kind: optionKinds.record,
    id: target.id,
    label: targetLabel(target),
  }));
  const text = typed.trim();
  const offered: Option[] = [
    ...recordOptions,
    ...(onCreate && text ? [{ kind: optionKinds.create, query: text }] : []),
    { kind: optionKinds.browse },
  ];
  const optionText = (option: Option) =>
    option.kind === optionKinds.record
      ? option.label
      : option.kind === optionKinds.create
        ? t('records.quickCreate.createNamedEllipsis', { query: option.query })
        : t('records.quickCreate.browse');
  return (
    // The input, its preview and the picker read as one field.
    <Stack aria-label={label} role="group" sx={{ minWidth: 0 }}>
      <Autocomplete<Option, false, false, false>
        disabled={disabled}
        // The server searches; every offered option is a match.
        filterOptions={(all) => all}
        fullWidth
        getOptionKey={(option) =>
          option.kind === optionKinds.record ? option.id : option.kind
        }
        getOptionLabel={optionText}
        inputValue={open ? typed : (selected?.label ?? '')}
        isOptionEqualToValue={(option, current) =>
          option.kind === optionKinds.record &&
          current.kind === optionKinds.record &&
          option.id === current.id
        }
        loading={targets.isFetching}
        loadingText={t('records.loadingOptions')}
        noOptionsText={t('records.noRelationshipOptions')}
        onChange={(_event, option) => {
          if (!option) onChange('');
          else if (option.kind === optionKinds.record) onChange(option.id);
          else if (option.kind === optionKinds.create) onCreate?.(option.query);
          else onBrowse();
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
                    {targets.isFetching && open && (
                      <CircularProgress color="inherit" size={smallIconSize} />
                    )}
                    {previewAction}
                    {params.slotProps.input.endAdornment}
                    <Tooltip title={browseLabel}>
                      <span>
                        <IconButton
                          aria-label={browseLabel}
                          color="primary"
                          disabled={disabled}
                          onClick={onBrowse}
                          size="small"
                        >
                          <RelationshipPickerIcon size={smallIconSize} />
                        </IconButton>
                      </span>
                    </Tooltip>
                  </>
                ),
              },
            }}
          />
        )}
        renderOption={({ key, ...props }, option) => (
          <Box component="li" key={key} {...props}>
            {option.kind === optionKinds.record ? (
              option.label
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
        value={selected}
      />
      {previewDetails}
    </Stack>
  );
};

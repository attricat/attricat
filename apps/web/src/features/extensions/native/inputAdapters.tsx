import {
  Autocomplete,
  type AutocompleteRenderInputParams,
  Button,
  Checkbox,
  FormControl,
  FormControlLabel,
  FormHelperText,
  IconButton,
  InputAdornment,
  MenuItem,
  Switch,
  TextField,
  Tooltip,
} from '@mui/material';
import { useContext, useEffect, useId, useRef, useState } from 'react';
import { compactIconSize, smallIconSize } from '../../../components/iconSizes';
import type { HostIcon } from '../constants';
import { renderHostIcon } from '../hostIcons';
import { nativeUiBudgets } from './constants';
import {
  NativeDirectionContext,
  NativeFieldLabelContext,
  nativeDirections,
  type NativeFieldLabel,
} from './nativeContexts';
import {
  type AdapterProps,
  text,
  flag,
  useFocusMethod,
} from './adapterSupport';

/** The narrowest an input gets beside others in a row. */
const inputMinimumWidth = '12rem';

/**
 * Keeps typing local and sends changes once it pauses, flushing on blur and
 * submit. A new value from the extension replaces the draft only when it
 * differs from what the host last sent, so typing is never overwritten by an
 * echo of itself.
 */
const useDebouncedInput = <T,>(
  value: T,
  emit: AdapterProps['emit'],
  format: (value: T) => string,
  parse: (text: string) => T | undefined,
) => {
  const [draft, setDraft] = useState(() => format(value));
  const [seen, setSeen] = useState(value);
  const [sent, setSent] = useState(value);
  const timer = useRef<number | undefined>(undefined);
  if (!Object.is(value, seen)) {
    setSeen(value);
    if (!Object.is(value, sent)) {
      setSent(value);
      setDraft(format(value));
    }
  }
  useEffect(() => () => window.clearTimeout(timer.current), []);
  const flush = (text: string) => {
    window.clearTimeout(timer.current);
    const next = parse(text);
    if (next === undefined || Object.is(next, sent)) return;
    setSent(next);
    emit('change', { value: next });
  };
  const change = (text: string) => {
    setDraft(text);
    window.clearTimeout(timer.current);
    timer.current = window.setTimeout(
      () => flush(text),
      nativeUiBudgets.inputDebounce,
    );
  };
  return { draft, change, flush };
};

const sameText = (value: string) => value;

/**
 * The host field's label, when this input hides its own inside an attribute
 * editor and is the first to do so; it then draws that label on its outline.
 */
const useFieldLabel = (props: Record<string, unknown>) => {
  const field = useContext(NativeFieldLabelContext);
  const id = useId();
  const [owns, setOwns] = useState(false);
  const hidden = flag(props.hideLabel);
  useEffect(() => {
    if (!field || !hidden) return;
    field.claim(id, setOwns);
    return () => field.release(id);
  }, [field, hidden, id]);
  return owns ? field : undefined;
};

/**
 * Label, help, error and width props every host input shares. An input fills
 * a column but keeps its own width in a row, so a horizontal stack can lay
 * out several side by side.
 */
const useInputChrome = (props: Record<string, unknown>) => {
  const fieldLabel: NativeFieldLabel | undefined = useFieldLabel(props);
  const inRow =
    useContext(NativeDirectionContext) === nativeDirections.horizontal;
  const label = text(props.label) ?? '';
  const hidden = flag(props.hideLabel) && !fieldLabel;
  const error = text(props.error);
  return {
    label: fieldLabel ? fieldLabel.text : hidden ? undefined : label,
    slotProps: { htmlInput: { 'aria-label': hidden ? label : undefined } },
    error: Boolean(error) || Boolean(fieldLabel?.error),
    helperText: error ?? text(props.helperText),
    disabled: flag(props.disabled),
    required: flag(props.required) || Boolean(fieldLabel?.required),
    fullWidth: !inRow,
    sx: inRow ? { minWidth: inputMinimumWidth } : undefined,
    // Standing in for a record field, it takes that field's size.
    size: fieldLabel ? ('medium' as const) : ('small' as const),
  };
};

export const ButtonAdapter = ({
  props,
  children,
  emit,
  provideMethods,
}: AdapterProps) => {
  const ref = useFocusMethod(provideMethods);
  const icon = text(props.icon) as HostIcon | undefined;
  return (
    <Button
      color={props.tone === 'danger' ? 'error' : 'primary'}
      disabled={flag(props.disabled)}
      loading={flag(props.loading)}
      onClick={() => emit('press', {})}
      ref={ref as React.Ref<HTMLButtonElement>}
      startIcon={icon ? renderHostIcon(icon, compactIconSize) : undefined}
      variant={
        props.variant === 'primary'
          ? 'contained'
          : props.variant === 'text'
            ? 'text'
            : 'outlined'
      }
    >
      {children}
    </Button>
  );
};

export const IconButtonAdapter = ({
  props,
  emit,
  provideMethods,
}: AdapterProps) => {
  const ref = useFocusMethod(provideMethods);
  const label = text(props.label) ?? '';
  return (
    <Tooltip title={label}>
      <span>
        <IconButton
          aria-label={label}
          color={props.tone === 'danger' ? 'error' : 'default'}
          disabled={flag(props.disabled)}
          onClick={() => emit('press', {})}
          ref={ref as React.Ref<HTMLButtonElement>}
        >
          {renderHostIcon(props.icon as HostIcon, smallIconSize)}
        </IconButton>
      </span>
    </Tooltip>
  );
};

export const TextFieldAdapter = ({
  props,
  emit,
  listens,
  provideMethods,
}: AdapterProps) => {
  const ref = useFocusMethod(provideMethods);
  const { draft, change, flush } = useDebouncedInput(
    text(props.value) ?? '',
    emit,
    sameText,
    sameText,
  );
  const suggestions = (props.suggestions as string[] | undefined) ?? [];
  const [listOpen, setListOpen] = useState(false);
  const highlighted = useRef<string | null>(null);
  const multiline = flag(props.multiline);
  const chrome = useInputChrome(props);
  // Autocomplete hands its input wiring over in `slotProps`; keep it.
  const field = (
    params: Partial<AutocompleteRenderInputParams> & {
      value?: string;
      onChange?: (event: React.ChangeEvent<HTMLInputElement>) => void;
    } = {},
  ) => (
    <TextField
      {...params}
      {...chrome}
      inputRef={ref}
      multiline={multiline}
      onBlur={() => flush(draft)}
      onKeyDown={(event) => {
        if (event.key !== 'Enter' || multiline) return;
        // Enter picks the highlighted suggestion, which reports itself; this
        // handler runs first and would send the text typed so far.
        if (listOpen && highlighted.current !== null) return;
        // The last change goes first, so a host committing on Enter sees it.
        flush(draft);
        if (listens('submit')) emit('submit', { value: draft });
      }}
      placeholder={text(props.placeholder)}
      rows={multiline ? Number(props.rows ?? 3) : undefined}
      slotProps={{
        ...params.slotProps,
        htmlInput: {
          ...params.slotProps?.htmlInput,
          ...chrome.slotProps.htmlInput,
          maxLength: props.maxLength as number | undefined,
          readOnly: flag(props.readOnly),
          style: flag(props.monospace)
            ? { fontFamily: 'monospace' }
            : undefined,
        },
      }}
    />
  );
  // An input that takes suggestions stays one control while they come and
  // go, so typing never loses focus to a remount.
  if (props.suggestions === undefined || multiline)
    return field({
      value: draft,
      onChange: (event: React.ChangeEvent<HTMLInputElement>) =>
        change(event.target.value),
    });
  // The extension computes complete suggestions; the host only lists them.
  return (
    <Autocomplete
      disableClearable
      disabled={chrome.disabled}
      filterOptions={(options) => options}
      freeSolo
      inputValue={draft}
      onClose={() => {
        highlighted.current = null;
        setListOpen(false);
      }}
      onHighlightChange={(_, option) => {
        highlighted.current = option;
      }}
      onOpen={() => setListOpen(true)}
      // Open only with suggestions to show, so Escape reaches the field
      // (an inline edit restores its value) instead of closing an empty list.
      open={listOpen && suggestions.length > 0}
      onChange={(_, value) => {
        if (typeof value !== 'string') return;
        change(value);
        flush(value);
      }}
      onInputChange={(_, value, reason) => {
        if (reason !== 'input') return;
        // MUI drops the highlight here without reporting it.
        highlighted.current = null;
        change(value);
      }}
      options={suggestions}
      readOnly={flag(props.readOnly)}
      renderInput={(params) => field(params)}
      value={draft}
    />
  );
};

const formatNumber = (value: number | null) =>
  value === null ? '' : String(value);

const parseNumber = (value: string) => {
  if (value.trim() === '') return null;
  const parsed = Number(value);
  return Number.isFinite(parsed) ? parsed : undefined;
};

export const NumberFieldAdapter = ({
  props,
  emit,
  provideMethods,
}: AdapterProps) => {
  const ref = useFocusMethod(provideMethods);
  const { draft, change, flush } = useDebouncedInput<number | null>(
    typeof props.value === 'number' ? props.value : null,
    emit,
    formatNumber,
    parseNumber,
  );
  const chrome = useInputChrome(props);
  const unit = text(props.unit);
  return (
    <TextField
      {...chrome}
      inputRef={ref}
      onBlur={() => flush(draft)}
      onChange={(event) => change(event.target.value)}
      onKeyDown={(event) => {
        // The last change goes first, so a form submitting on Enter sees it.
        if (event.key === 'Enter') flush(draft);
      }}
      placeholder={text(props.placeholder)}
      slotProps={{
        htmlInput: {
          ...chrome.slotProps.htmlInput,
          inputMode: 'decimal',
          max: props.maximum as number | undefined,
          min: props.minimum as number | undefined,
          readOnly: flag(props.readOnly),
          step: props.step as number | undefined,
        },
        input: unit
          ? {
              endAdornment: (
                <InputAdornment position="end">{unit}</InputAdornment>
              ),
            }
          : undefined,
      }}
      type="number"
      value={draft}
    />
  );
};

type Option = { value: string; label: string; disabled?: boolean };

export const SelectAdapter = ({
  props,
  emit,
  provideMethods,
}: AdapterProps) => {
  const ref = useFocusMethod(provideMethods);
  const options = (props.options as Option[] | undefined) ?? [];
  const value = text(props.value) ?? '';
  const chrome = useInputChrome(props);
  return (
    <TextField
      {...chrome}
      inputRef={ref}
      onChange={(event) =>
        emit('change', { value: event.target.value || null })
      }
      select
      slotProps={{
        ...chrome.slotProps,
        select: {
          displayEmpty: Boolean(props.placeholder),
          inputProps: chrome.slotProps.htmlInput,
        },
      }}
      value={value}
    >
      {props.placeholder ? (
        <MenuItem disabled value="">
          {text(props.placeholder)}
        </MenuItem>
      ) : null}
      {options.map((option) => (
        <MenuItem
          disabled={option.disabled}
          key={option.value}
          value={option.value}
        >
          {option.label}
        </MenuItem>
      ))}
    </TextField>
  );
};

const toggle = (Control: typeof Checkbox | typeof Switch) =>
  function ToggleAdapter({ props, emit, provideMethods }: AdapterProps) {
    const ref = useFocusMethod<HTMLInputElement>(provideMethods);
    const helper = text(props.helperText);
    return (
      <FormControl disabled={flag(props.disabled)}>
        <FormControlLabel
          control={
            <Control
              checked={flag(props.checked)}
              slotProps={{ input: { ref } }}
              onChange={(event) =>
                emit('change', { checked: event.target.checked })
              }
            />
          }
          label={text(props.label) ?? ''}
        />
        {helper && <FormHelperText>{helper}</FormHelperText>}
      </FormControl>
    );
  };

export const CheckboxAdapter = toggle(Checkbox);

export const SwitchAdapter = toggle(Switch);

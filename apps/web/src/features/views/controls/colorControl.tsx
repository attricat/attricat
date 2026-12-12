import {
  Box,
  FormControl,
  FormHelperText,
  FormLabel,
  IconButton,
  Popover,
  Stack,
  TextField,
  Tooltip,
  Typography,
} from '@mui/material';
import { PencilIcon } from 'lucide-react';
import { useEffect, useId, useRef, useState, type ChangeEvent } from 'react';
import { useTranslation } from 'react-i18next';
import { focusRing, monoFontFamily } from '../../../app/theme';
import { EmptyValue } from '../../../components/EmptyValue';
import { FieldHint } from '../../../components/FieldHint';
import { compactIconSize } from '../../../components/iconSizes';
import { useLatestCallback } from '../../../components/useLatestCallback';
import { attributeLabel } from '../../records/recordDisplay';
import type {
  ValueEditorProps,
  ValueRenderer,
} from '../components/componentTypes';
import {
  COLOR_EDIT_BUTTON_PADDING,
  COLOR_PICKER_SEED,
  COLOR_POPOVER_WIDTH,
  COLOR_SWATCH_SIZE,
  COLOR_VALUE_SWATCH_SIZE,
  parseColor,
  validateColor,
} from './color';
import { CopyableText } from './CopyableText';
import { EachValue } from './EachValue';
import { valueText } from './valueText';

export const ColorEditor = ({
  attribute,
  value,
  disabled,
  required,
  error,
  helperText,
  onChange,
}: ValueEditorProps) => {
  const { t } = useTranslation();
  const helpId = useId();
  const [anchor, setAnchor] = useState<HTMLElement | null>(null);
  const hexInput = useRef<HTMLInputElement>(null);
  const label = attributeLabel(attribute);
  const problem = error ?? validateColor(value);
  const help = problem ?? (helperText && <FieldHint>{helperText}</FieldHint>);
  // While the picker is open the swatch follows it, but the field changes
  // only once a colour is picked: each move would otherwise save it.
  const [picking, setPicking] = useState<string | null>(null);
  const color = picking ?? parseColor(value);
  const change = (next: string) => {
    if (!disabled) onChange(next);
  };
  const picker = useRef<HTMLInputElement>(null);
  const pick = useLatestCallback((next: string) => {
    setPicking(null);
    change(next);
  });
  useEffect(() => {
    // React reports a colour input's moves as changes; the native `change`
    // event fires once, when the picker closes on a colour.
    const input = picker.current;
    if (!input) return;
    const listener = () => pick(input.value);
    input.addEventListener('change', listener);
    return () => input.removeEventListener('change', listener);
  }, [pick]);
  return (
    // The picker is the control; typing a hex value is tucked into a
    // popover for the rare exact adjustment.
    <FormControl
      aria-describedby={help ? helpId : undefined}
      component="fieldset"
      disabled={disabled}
      error={Boolean(problem)}
      fullWidth
      required={required}
    >
      <FormLabel component="legend" sx={{ mb: 0.5, p: 0 }}>
        {label}
      </FormLabel>
      <Stack direction="row" spacing={2} sx={{ alignItems: 'center' }}>
        <Box
          sx={{
            borderRadius: 1,
            flexShrink: 0,
            height: COLOR_SWATCH_SIZE,
            position: 'relative',
            width: COLOR_SWATCH_SIZE,
            '&:focus-within': focusRing,
          }}
        >
          {/* The native picker sits invisibly over the swatch it sets. */}
          <Box
            aria-hidden
            sx={{
              border: 1,
              borderColor: 'divider',
              borderRadius: 'inherit',
              height: '100%',
              opacity: disabled ? 0.5 : 1,
              // An unset colour reads as empty, not as the picker's seed.
              ...(color
                ? { bgcolor: color }
                : {
                    background: (theme) =>
                      `linear-gradient(to top right, transparent calc(50% - 1px), ${theme.palette.text.disabled} 50%, transparent calc(50% + 1px))`,
                  }),
            }}
          />
          <Box
            component="input"
            type="color"
            value={color ?? COLOR_PICKER_SEED}
            disabled={disabled}
            aria-label={t('views.colorPickerFor', { attribute: label })}
            aria-describedby={help ? helpId : undefined}
            onChange={(event: ChangeEvent<HTMLInputElement>) => {
              // The final `change` is the listener's; only moves preview.
              if (event.nativeEvent.type !== 'change')
                setPicking(event.target.value);
            }}
            ref={picker}
            sx={{
              cursor: disabled ? 'default' : 'pointer',
              height: '100%',
              inset: 0,
              m: 0,
              opacity: 0,
              p: 0,
              position: 'absolute',
              width: '100%',
            }}
          />
        </Box>
        {(picking ?? value) ? (
          <CopyableText
            value={picking ?? value}
            sx={{ fontFamily: monoFontFamily }}
          />
        ) : (
          <EmptyValue />
        )}
        <Tooltip title={t('views.colorEditValue')}>
          <span>
            <IconButton
              aria-label={t('views.colorEditValueFor', { attribute: label })}
              disabled={disabled}
              onClick={(event) => setAnchor(event.currentTarget)}
              sx={{ p: COLOR_EDIT_BUTTON_PADDING }}
            >
              <PencilIcon size={compactIconSize} />
            </IconButton>
          </span>
        </Tooltip>
      </Stack>
      {help && <FormHelperText id={helpId}>{help}</FormHelperText>}
      <Popover
        anchorEl={anchor}
        anchorOrigin={{ horizontal: 'left', vertical: 'bottom' }}
        onClose={() => setAnchor(null)}
        open={Boolean(anchor)}
        slotProps={{
          transition: { onEntered: () => hexInput.current?.focus() },
        }}
      >
        <Box sx={{ p: 2, width: COLOR_POPOVER_WIDTH }}>
          <TextField
            inputRef={hexInput}
            fullWidth
            label={label}
            value={value}
            disabled={disabled}
            error={Boolean(problem)}
            helperText={problem ?? t('views.colorFormat')}
            onChange={(event) => change(event.target.value)}
            onKeyDown={(event) => {
              if (event.key !== 'Enter') return;
              // Focus returns to the edit button as the popover closes; without
              // this, the same key press would click it open again.
              event.preventDefault();
              setAnchor(null);
            }}
            slotProps={{
              htmlInput: {
                spellCheck: false,
                autoCapitalize: 'none',
                style: { fontFamily: monoFontFamily },
              },
            }}
          />
        </Box>
      </Popover>
    </FormControl>
  );
};

/** Opaque hex colors show a swatch beside the stored text. */
export const ColorValue: ValueRenderer = ({ value }) => (
  <EachValue
    value={value}
    direction="row"
    renderItem={(item) => {
      const color = parseColor(item);
      return (
        <Stack direction="row" spacing={1} sx={{ alignItems: 'center' }}>
          {color && (
            <Box
              aria-hidden="true"
              sx={{
                bgcolor: color,
                border: 1,
                borderColor: 'divider',
                width: COLOR_VALUE_SWATCH_SIZE,
                height: COLOR_VALUE_SWATCH_SIZE,
                flexShrink: 0,
              }}
            />
          )}
          {color && typeof item === 'string' ? (
            <CopyableText value={item} />
          ) : (
            <Typography variant="body2" sx={{ overflowWrap: 'anywhere' }}>
              {valueText(item)}
            </Typography>
          )}
        </Stack>
      );
    }}
  />
);

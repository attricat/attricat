import { Autocomplete, TextField } from '@mui/material';
import { useState } from 'react';
import type { FieldPathOption } from '../fieldPaths';

/**
 * Picks one more field for a list, such as a table column, and clears for
 * the next. With `freeSolo`, a typed path is added on Enter.
 */
export const AddFieldPicker = ({
  disabled,
  freeSolo = false,
  helperText,
  label,
  onAdd,
  options,
}: {
  disabled: boolean;
  freeSolo?: boolean;
  helperText?: string;
  label: string;
  onAdd: (path: string) => void;
  options: readonly FieldPathOption[];
}) => {
  // A new key resets the field once a value is added.
  const [round, setRound] = useState(0);
  const add = (path: string) => {
    const trimmed = path.trim();
    if (!trimmed) return;
    onAdd(trimmed);
    setRound((current) => current + 1);
  };
  return (
    <Autocomplete<FieldPathOption | string, false, false, boolean>
      disabled={disabled}
      freeSolo={freeSolo}
      getOptionKey={(option) =>
        typeof option === 'string' ? option : option.path
      }
      getOptionLabel={(option) =>
        typeof option === 'string' ? option : option.label
      }
      key={round}
      onChange={(_, value) => {
        if (value) add(typeof value === 'string' ? value : value.path);
      }}
      options={options}
      renderInput={(params) => (
        <TextField
          {...params}
          helperText={helperText}
          label={label}
          size="small"
        />
      )}
      renderOption={({ key, ...props }, option) => (
        <li key={key} {...props}>
          {typeof option === 'string' ? option : option.label}
        </li>
      )}
      size="small"
    />
  );
};

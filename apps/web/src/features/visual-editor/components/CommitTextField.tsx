import { TextField, type TextFieldProps } from '@mui/material';
import { useState } from 'react';

/**
 * A text field that keeps typing to itself and commits on blur or Enter,
 * for values that only make sense whole, such as a code or a number.
 * `validate` returns why a value cannot be committed; it then stays shown
 * with that message until corrected or reset with Escape.
 */
export const CommitTextField = ({
  onCommit,
  validate,
  value,
  helperText,
  ...props
}: Omit<TextFieldProps, 'onChange' | 'value' | 'error'> & {
  onCommit: (value: string) => void;
  validate?: (value: string) => string | undefined;
  value: string;
}) => {
  const [draft, setDraft] = useState<{ base: string; text: string }>();
  // A new value from outside replaces what is being typed.
  const editing =
    draft !== undefined && draft.base === value ? draft : undefined;
  const text = editing?.text ?? value;
  const problem = editing ? validate?.(editing.text) : undefined;
  const commit = () => {
    if (!editing || problem) return;
    setDraft(undefined);
    if (editing.text !== value) onCommit(editing.text);
  };
  return (
    <TextField
      {...props}
      error={Boolean(problem)}
      helperText={problem ?? helperText}
      onBlur={commit}
      onChange={(event) => setDraft({ base: value, text: event.target.value })}
      onKeyDown={(event) => {
        if (event.key === 'Enter') {
          event.preventDefault();
          commit();
        } else if (event.key === 'Escape' && editing) {
          event.stopPropagation();
          setDraft(undefined);
        }
      }}
      value={text}
    />
  );
};

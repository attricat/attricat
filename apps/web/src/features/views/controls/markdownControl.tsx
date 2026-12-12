import { EmptyValue } from '../../../components/EmptyValue';
import { MarkdownContent } from '../../markdown/MarkdownContent';
import { MarkdownEditor } from '../../markdown/MarkdownEditor';
import { attributeLabel } from '../../records/recordDisplay';
import type {
  ValueEditorProps,
  ValueRenderer,
} from '../components/componentTypes';

export const MarkdownFieldEditor = ({
  attribute,
  value,
  disabled,
  required,
  error,
  helperText,
  onChange,
}: ValueEditorProps) => (
  <MarkdownEditor
    label={attributeLabel(attribute)}
    value={value}
    disabled={disabled}
    required={required}
    error={error}
    helperText={helperText}
    onChange={onChange}
  />
);

export const MarkdownValue: ValueRenderer = ({ value }) =>
  typeof value === 'string' && value.trim() ? (
    <MarkdownContent value={value} />
  ) : (
    <EmptyValue />
  );

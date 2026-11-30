import { Box, TableCell } from '@mui/material';
import type { Attribute } from '../../records/api';
import { RecordFormAttributeEditor } from '../../records/components/RecordFormAttributeEditor';
import {
  suffixText,
  ValueSuffixContext,
  type ColumnSuffixes,
  type SuffixValues,
} from '../suffixes';
import { cellEditorSx } from './cellEditorSx';
import type { IncomingRowModel } from './incomingRowModel';

/**
 * The cells of a new record in an incoming relationship table: an editor in
 * each column the record can be given a value in, and an empty cell in the
 * others.
 */
export const IncomingRowCells = ({
  columns,
  contextId,
  disabled,
  fieldErrors,
  fields,
  model,
  onChange,
  suffixes,
  suffixValues,
  suggestionNotes,
}: {
  columns: readonly Attribute[];
  contextId: string | null;
  disabled: boolean;
  fieldErrors: Record<string, string>;
  /** Values by attribute code, including ones without a cell. */
  fields: Readonly<Record<string, string>>;
  model: IncomingRowModel;
  onChange: (attribute: Attribute, value: string) => void;
  suffixes: ColumnSuffixes;
  suffixValues: SuffixValues;
  suggestionNotes: Readonly<Record<string, string>>;
}) => {
  const filledByTarget = model.filledByTarget(fields);
  return columns.map((column) => {
    const attribute = model.cells.get(column.code);
    return (
      <TableCell key={column.code}>
        {attribute && (
          <Box sx={cellEditorSx}>
            <ValueSuffixContext
              value={suffixText(suffixes.get(attribute.code), suffixValues)}
            >
              <RecordFormAttributeEditor
                attribute={attribute}
                component={model.editComponents.get(attribute.code)}
                contextId={contextId}
                defaultContextId={contextId}
                disabled={disabled}
                existingValues={[]}
                fieldErrors={fieldErrors}
                onChange={(value) => onChange(attribute, value)}
                required={
                  model.requiredAttributes.includes(attribute.code) &&
                  !filledByTarget.has(attribute.code)
                }
                resolvedValues={{}}
                suggestionNotes={suggestionNotes}
                value={fields[attribute.code] ?? ''}
              />
            </ValueSuffixContext>
          </Box>
        )}
      </TableCell>
    );
  });
};

import { useMutation } from '@tanstack/react-query';
import {
  Alert,
  Box,
  Button,
  MenuItem,
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableRow,
  TextField,
  Typography,
} from '@mui/material';
import { FlaskConicalIcon } from 'lucide-react';
import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { SectionPaper } from '../../components/SectionPaper';
import { ApiErrorAlert } from '../../components/ApiErrorAlert';
import { attributeLabel } from '../records/recordDisplay';
import { previewRecordImport } from './api';
import { DEFAULT_CONTEXT_CODE, csvSeparators } from './constants';
import {
  choiceFor,
  draftMapping,
  initialDraft,
  missingKeyAttributes,
  repeatedColumns,
  type ColumnChoice,
  type MappingDraft,
} from './mapping';
import type { RecordImport, RecordImportOptions } from './schemas';

/** The select value of a column left out of the import. */
const IGNORED = '';
/** The select value of "only create records". */
const CREATE_ONLY = '';

/** Select props that show an option whose value is empty. */
const showEmpty = {
  inputLabel: { shrink: true },
  select: { displayEmpty: true },
} as const;

const separatorKeys = {
  [csvSeparators.comma]: 'comma',
  [csvSeparators.semicolon]: 'semicolon',
  [csvSeparators.tab]: 'tab',
} as const;

/** Which attribute each file column fills, and how rows find their records. */
export const RecordImportMappingSection = ({
  cancelError,
  cancelling,
  onCancel,
  onPreviewStarted,
  options,
  recordImport,
}: {
  cancelError: Error | null;
  cancelling: boolean;
  onCancel: () => void;
  onPreviewStarted: (next: RecordImport) => void;
  options: RecordImportOptions;
  recordImport: RecordImport;
}) => {
  const { t } = useTranslation();
  const [draft, setDraft] = useState<MappingDraft>(() =>
    initialDraft(recordImport),
  );
  const preview = useMutation({
    mutationFn: () => previewRecordImport(recordImport.id, draftMapping(draft)),
    onSuccess: onPreviewStarted,
  });
  const attributes = new Map(
    options.attributes.map((attribute) => [attribute.code, attribute]),
  );
  const repeated = repeatedColumns(draft);
  const missingKey = missingKeyAttributes(draft, options);
  const mapped = draftMapping(draft).columns.length;
  const blocked = mapped === 0 || repeated.size > 0 || missingKey.length > 0;
  const setColumn = (column: number, choice: ColumnChoice | undefined) =>
    setDraft((current) => ({
      ...current,
      columns: { ...current.columns, [column]: choice },
    }));
  const nameOf = (code: string) => {
    const attribute = attributes.get(code);
    return attribute ? attributeLabel(attribute) : code;
  };
  return (
    <SectionPaper aria-labelledby="record-import-mapping">
      <Typography component="h2" id="record-import-mapping" variant="h6">
        {t('recordImports.mapping.title')}
      </Typography>
      <Typography color="textSecondary" sx={{ mt: 1 }} variant="body2">
        {t('recordImports.mapping.description', {
          file: recordImport.file_name,
          count: recordImport.row_count,
          separator: t(
            `recordImports.separators.${separatorKeys[recordImport.separator]}`,
          ),
        })}
      </Typography>
      <Box sx={{ mt: 2, overflowX: 'auto' }}>
        <Table size="small">
          <TableHead>
            <TableRow>
              <TableCell>{t('recordImports.mapping.column')}</TableCell>
              <TableCell>{t('recordImports.mapping.samples')}</TableCell>
              <TableCell>{t('recordImports.mapping.attribute')}</TableCell>
              <TableCell>{t('recordImports.mapping.details')}</TableCell>
            </TableRow>
          </TableHead>
          <TableBody>
            {recordImport.columns.map((fileColumn) => {
              const choice = draft.columns[fileColumn.column];
              const attribute = choice && attributes.get(choice.attribute_code);
              const columnLabel =
                fileColumn.header ||
                t('recordImports.mapping.unnamedColumn', {
                  number: fileColumn.column + 1,
                });
              return (
                <TableRow key={fileColumn.column}>
                  <TableCell sx={{ fontWeight: 'fontWeightBold' }}>
                    {columnLabel}
                  </TableCell>
                  <TableCell sx={{ maxWidth: 240 }}>
                    <Typography
                      color="textSecondary"
                      noWrap
                      title={fileColumn.samples.join(', ')}
                      variant="body2"
                    >
                      {fileColumn.samples.join(', ')}
                    </Typography>
                  </TableCell>
                  <TableCell sx={{ minWidth: 220 }}>
                    <TextField
                      error={repeated.has(fileColumn.column)}
                      fullWidth
                      helperText={
                        repeated.has(fileColumn.column)
                          ? t('recordImports.mapping.repeated')
                          : undefined
                      }
                      label={t('recordImports.mapping.attributeFor', {
                        column: columnLabel,
                      })}
                      onChange={(event) => {
                        const next = attributes.get(event.target.value);
                        setColumn(
                          fileColumn.column,
                          next ? choiceFor(next) : undefined,
                        );
                      }}
                      select
                      size="small"
                      // "Don't import" is the empty value, which shows too.
                      slotProps={showEmpty}
                      value={choice?.attribute_code ?? IGNORED}
                    >
                      <MenuItem value={IGNORED}>
                        <em>{t('recordImports.mapping.ignore')}</em>
                      </MenuItem>
                      {options.attributes.map((option) => (
                        <MenuItem key={option.code} value={option.code}>
                          {attributeLabel(option)} ({option.code})
                        </MenuItem>
                      ))}
                    </TextField>
                  </TableCell>
                  <TableCell sx={{ minWidth: 200 }}>
                    <Box sx={{ display: 'grid', gap: 1 }}>
                      {choice &&
                        attribute?.contextual &&
                        options.contexts.length > 1 && (
                          <TextField
                            label={t('recordImports.mapping.context')}
                            onChange={(event) =>
                              setColumn(fileColumn.column, {
                                ...choice,
                                context_code: event.target.value,
                              })
                            }
                            select
                            size="small"
                            value={choice.context_code ?? DEFAULT_CONTEXT_CODE}
                          >
                            {options.contexts.map((context) => (
                              <MenuItem key={context} value={context}>
                                {context}
                              </MenuItem>
                            ))}
                          </TextField>
                        )}
                      {choice &&
                        attribute &&
                        attribute.relationship_matches.length > 1 && (
                          <TextField
                            label={t('recordImports.mapping.match')}
                            onChange={(event) =>
                              setColumn(fileColumn.column, {
                                ...choice,
                                relationship_match:
                                  attribute.relationship_matches.find(
                                    (match) => match === event.target.value,
                                  ),
                              })
                            }
                            select
                            size="small"
                            value={
                              choice.relationship_match ??
                              attribute.relationship_matches[0]
                            }
                          >
                            {attribute.relationship_matches.map((match) => (
                              <MenuItem key={match} value={match}>
                                {t(`recordImports.matches.${match}`)}
                              </MenuItem>
                            ))}
                          </TextField>
                        )}
                    </Box>
                  </TableCell>
                </TableRow>
              );
            })}
          </TableBody>
        </Table>
      </Box>
      <TextField
        helperText={t('recordImports.mapping.updateKeyHint')}
        label={t('recordImports.mapping.updateKey')}
        onChange={(event) =>
          setDraft((current) => ({
            ...current,
            updateKey: event.target.value || null,
          }))
        }
        select
        size="small"
        slotProps={showEmpty}
        sx={{ mt: 3, minWidth: 280 }}
        value={draft.updateKey ?? CREATE_ONLY}
      >
        <MenuItem value={CREATE_ONLY}>
          {t('recordImports.mapping.createOnly')}
        </MenuItem>
        {options.unique_keys.map((key) => (
          <MenuItem key={key.code} value={key.code}>
            {t('recordImports.mapping.matchByKey', {
              attributes: key.attributes.map(nameOf).join(', '),
            })}
          </MenuItem>
        ))}
      </TextField>
      {missingKey.length > 0 && (
        <Alert severity="warning" sx={{ mt: 2 }}>
          {t('recordImports.mapping.missingKey', {
            attributes: missingKey.map(nameOf).join(', '),
          })}
        </Alert>
      )}
      {mapped === 0 && (
        <Alert severity="info" sx={{ mt: 2 }}>
          {t('recordImports.mapping.nothingMapped')}
        </Alert>
      )}
      <ApiErrorAlert error={preview.error ?? cancelError} sx={{ mt: 2 }} />
      <Box sx={{ display: 'flex', flexWrap: 'wrap', gap: 1, mt: 3 }}>
        <Button
          disabled={blocked || preview.isPending}
          onClick={() => preview.mutate()}
          startIcon={<FlaskConicalIcon />}
          variant="contained"
        >
          {t('recordImports.mapping.check')}
        </Button>
        <Button
          disabled={cancelling}
          onClick={() => {
            // Only the newest failure is shown.
            preview.reset();
            onCancel();
          }}
        >
          {t('recordImports.discard')}
        </Button>
      </Box>
    </SectionPaper>
  );
};

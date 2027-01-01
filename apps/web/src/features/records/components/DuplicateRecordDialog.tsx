import { Stack } from '@mui/material';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useNavigate } from '@tanstack/react-router';
import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import {
  duplicateRecord,
  getDuplicatePreview,
  type Attribute,
  type AttricatRecord,
  type NewAttributeValue,
} from '../api';
import { recordFormOptions } from '../queryOptions';
import {
  entryValidationMessages,
  serializeAttributeValues,
  validateRecordForm,
} from '../recordForm';
import { relationshipIdsForField } from '../relationshipFormValues';
import { attributeValueKinds, attributeValueTypes } from '../valueTypes';
import { RecordAttributeEditor } from './RecordAttributeEditor';
import { invalidateRecordSearches } from '../invalidateRecord';
import { recordQueryKeys } from '../queryKeys';
import type { OwnedRecordCount } from '../schemas';
import { ConfirmDialog } from '../../../components/ConfirmDialog';
import { ApiRequestError } from '../../../api/request';
import { DUPLICATE_NEEDS_UNIQUE_VALUES_ERROR_CODE } from '../constants';
import { lexiconText } from '../../lexicon/lexicon';
import { formatList } from '../../../i18n/listFormat';

/**
 * Confirms copying a record, naming the records that are part of it
 * (its `owned_records`, such as an order's lines) which are copied with it,
 * then reports the copy. The copy leaves out unique key values; when the
 * record schema requires some, the dialog asks for new ones and sends them
 * with the duplicate, where they are validated like any new record's. If it
 * cannot ask, such as for a `readonly` attribute or a record that is part of
 * the record, the duplicate fails and the dialog offers creating another
 * record of its blueprint instead.
 */
export const DuplicateRecordDialog = ({
  blueprint,
  recordId,
  onClose,
  onDuplicated,
}: {
  /** The record's blueprint, offered when the record cannot be copied. */
  blueprint?: { code: string; name: string };
  recordId: string;
  onClose: () => void;
  onDuplicated: (copy: AttricatRecord) => void;
}) => {
  const { t } = useTranslation();
  const client = useQueryClient();
  const navigate = useNavigate();
  const preview = useQuery({
    queryKey: recordQueryKeys.duplicatePreview(recordId),
    queryFn: ({ signal }) => getDuplicatePreview(recordId, signal),
  });
  const requiredCodes = preview.data?.required_values ?? [];
  const form = useQuery({
    ...recordFormOptions(recordId),
    enabled: requiredCodes.length > 0,
  });
  const requiredAttributes = (form.data?.blueprint.attributes ?? []).filter(
    (attribute) =>
      requiredCodes.includes(attribute.code) && attribute.readonly !== true,
  );
  // Until the preview says which values to ask for, confirming would send
  // none; nor can it ask for them without the record's form.
  const fieldsMissing =
    preview.isPending || (requiredCodes.length > 0 && !form.data);
  const [fields, setFields] = useState<Record<string, string>>({});
  const [fieldErrors, setFieldErrors] = useState<Record<string, string>>({});
  const duplication = useMutation({
    mutationFn: (values: NewAttributeValue[]) =>
      duplicateRecord(recordId, values),
    onSuccess: (copy) => {
      void invalidateRecordSearches(client);
      onDuplicated(copy);
    },
  });
  const createInstead =
    blueprint &&
    duplication.error instanceof ApiRequestError &&
    duplication.error.code === DUPLICATE_NEEDS_UNIQUE_VALUES_ERROR_CODE;

  return (
    <ConfirmDialog
      confirmLabel={
        createInstead
          ? t('records.createAnother', {
              blueprint: lexiconText(blueprint.name),
            })
          : t('records.duplicateRecord')
      }
      error={duplication.error ?? preview.error ?? form.error}
      isPending={duplication.isPending}
      onClose={onClose}
      confirmDisabled={fieldsMissing}
      maxWidth={requiredAttributes.length > 0 ? 'sm' : undefined}
      onConfirm={() => {
        if (!createInstead) {
          const validation = validateRecordForm(
            requiredAttributes,
            fields,
            requiredCodes,
            null,
            entryValidationMessages(requiredAttributes),
          );
          setFieldErrors(validation.fieldErrors);
          if (Object.keys(validation.fieldErrors).length > 0) return;
          duplication.mutate(suppliedValues(requiredAttributes, fields));
          return;
        }
        onClose();
        void navigate({
          search: { blueprint: blueprint.code },
          to: '/records/new',
        });
      }}
      title={t('records.duplicateRecord')}
    >
      {t('records.duplicateRecordConfirmation')}
      <OwnedRecordsNotice owned={preview.data?.owned_records ?? []} />
      {requiredAttributes.length > 0 && (
        <>
          {' '}
          {t('records.duplicateRequiredValues', {
            count: requiredAttributes.length,
          })}
          <Stack spacing={2} sx={{ mt: 2 }}>
            {requiredAttributes.map((attribute) => (
              <RecordAttributeEditor
                attribute={attribute}
                contextId={null}
                disabled={duplication.isPending}
                error={fieldErrors[attribute.code]}
                files={[]}
                key={attribute.code}
                onChange={(value) => {
                  setFields((current) => ({
                    ...current,
                    [attribute.code]: value,
                  }));
                  setFieldErrors((current) =>
                    Object.fromEntries(
                      Object.entries(current).filter(
                        ([code]) => code !== attribute.code,
                      ),
                    ),
                  );
                }}
                required
                value={fields[attribute.code] ?? ''}
              />
            ))}
          </Stack>
        </>
      )}
    </ConfirmDialog>
  );
};

/** The default-context values the dialog's fields give the copy. */
const suppliedValues = (
  attributes: readonly Attribute[],
  fields: Record<string, string>,
): NewAttributeValue[] => [
  ...serializeAttributeValues(attributes, fields),
  ...attributes
    .filter(
      (attribute) => attribute.value_type === attributeValueTypes.relationship,
    )
    .flatMap((attribute) =>
      relationshipIdsForField(fields[attribute.code] ?? '').map(
        (target_record_id) => ({
          kind: attributeValueKinds.relationship,
          attribute_code: attribute.code,
          context_id: null,
          target_record_id,
        }),
      ),
    ),
];

/** Names the owned records a duplicate copies too, with their counts. */
const OwnedRecordsNotice = ({ owned }: { owned: OwnedRecordCount[] }) => {
  const { t } = useTranslation();
  if (owned.length === 0) return null;
  const count = owned.reduce((total, records) => total + records.count, 0);
  const records = formatList(
    owned.map((records) =>
      t('records.duplicateOwnedRecordCount', {
        blueprint: lexiconText(records.blueprint_name),
        number: records.count,
      }),
    ),
  );
  return <> {t('records.duplicateOwnedRecords', { count, records })}</>;
};

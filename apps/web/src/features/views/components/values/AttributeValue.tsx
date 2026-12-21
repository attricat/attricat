import { Box, Chip, Stack, Typography } from '@mui/material';
import { Link } from '@tanstack/react-router';
import { useContext } from 'react';
import { useTranslation } from 'react-i18next';
import { CompactFieldsContext } from '../../../records/components/compactFields';
import type { Attribute } from '../../../records/api';
import { fileDownloadUrl } from '../../../files/api';
import { ImageGallery } from '../../../files/ImageGallery';
import { EmptyValue } from '../../../../components/EmptyValue';
import { JsonBlock, JsonInline } from '../../../../components/JsonValue';
import { NewTabIcon } from '../../../../components/NewTabIcon';
import { AttributeValueText } from './AttributeValueText';
import { formatAttributeValue } from './formatAttributeValue';
import { attributeValueTypes } from '../../../records/valueTypes';
import { choiceOptions } from '../../../records/choices';
import { StatusOptionChip } from '../../../records/components/StatusOptionChip';
import { statusConfiguration } from '../../../records/status';
import { StatusValue } from '../../controls/statusControl';
import { principalConfiguration } from '../../../principals/principal';
import { PrincipalValue } from '../../../principals/PrincipalValue';
import {
  linkedRecordChipSx,
  linkedRecordFit,
  relatedRecordLinkProps,
  isRelationshipValue,
  singleLinkedRecord,
  useRelatedRecordPreview,
} from '../../../records/linkedRecord';
import {
  RelatedRecordPreviewDetails,
  RelatedRecordPreviewToggle,
} from '../../../records/components/RelatedRecordPreview';
import { FileNotes } from '../../../extensions/fieldNotes';

type FileValue = {
  id: string;
  filename: string;
  variants?: { kind: string }[];
}[];

const isFileValue = (value: unknown): value is FileValue =>
  Array.isArray(value) &&
  value.every(
    (item) =>
      typeof item === 'object' &&
      item !== null &&
      'id' in item &&
      'filename' in item &&
      typeof item.id === 'string' &&
      typeof item.filename === 'string',
  );

export const AttributeValue = ({
  attribute,
  value,
  compact = false,
  contextId,
  recordId,
}: {
  attribute: Attribute;
  value: unknown;
  compact?: boolean;
  contextId?: string;
  recordId?: string;
}) => {
  const { t } = useTranslation();
  // In a table cell links stay small and leave out the record's preview.
  const tight = useContext(CompactFieldsContext);
  const linkedRecord =
    compact || tight ? undefined : singleLinkedRecord(attribute, value);
  const preview = useRelatedRecordPreview(attribute, linkedRecord?.id);
  const status = statusConfiguration(attribute);
  if (status) return <StatusValue config={status} value={value} />;
  const choice = choiceOptions(attribute)?.find(({ code }) => code === value);
  if (choice?.color)
    return <StatusOptionChip label={choice.label} color={choice.color} />;
  if (principalConfiguration(attribute))
    return <PrincipalValue value={value} />;
  if (
    attribute.value_type === attributeValueTypes.relationship &&
    isRelationshipValue(value)
  ) {
    const items = value.items ?? [];
    if (compact)
      return (
        <Typography variant="body2">
          {items.length ? (
            t('views.linked', { count: items.length })
          ) : (
            <EmptyValue />
          )}
        </Typography>
      );
    const links = (
      <Stack
        direction="row"
        spacing={1}
        sx={{ alignItems: 'center', flexWrap: 'wrap' }}
        // A gap rather than margins lets the preview toggle align right.
        useFlexGap
      >
        {items.map((item) => (
          <Link
            key={item.id}
            params={{ recordId: item.id }}
            style={linkedRecordFit}
            title={item.display ?? item.id}
            to="/records/$recordId"
            {...relatedRecordLinkProps}
          >
            <Chip
              clickable
              icon={<NewTabIcon />}
              label={item.display ?? item.id}
              size={tight ? 'small' : undefined}
              sx={[linkedRecordFit, !tight && linkedRecordChipSx]}
            />
          </Link>
        ))}
        {value.truncated && (
          <Chip label={t('views.moreLinkedRecords')} variant="outlined" />
        )}
        {!items.length && <EmptyValue />}
        {preview && linkedRecord && (
          <RelatedRecordPreviewToggle
            label={linkedRecord.display ?? linkedRecord.id}
            preview={preview}
          />
        )}
      </Stack>
    );
    if (!preview || !linkedRecord) return links;
    // The link and the record it opens read as one field.
    return (
      <Box sx={{ border: 1, borderColor: 'divider', borderRadius: 1, p: 1.5 }}>
        {links}
        <RelatedRecordPreviewDetails
          label={linkedRecord.display ?? linkedRecord.id}
          preview={preview}
        />
      </Box>
    );
  }
  if (attribute.value_type === attributeValueTypes.file) {
    if (!isFileValue(value) || value.length === 0)
      return <EmptyValue label={t('views.noFiles')} />;

    if (compact) {
      return (
        <Typography variant="body2">
          {t('views.fileCount', { count: value.length })}
        </Typography>
      );
    }

    if (attribute.file_policy?.image_only) {
      return (
        <ImageGallery
          key={`${recordId ?? ''}:${contextId ?? ''}:${attribute.code}`}
          files={value}
        />
      );
    }

    return (
      <Stack spacing={1}>
        {value.map((file) => (
          <Stack
            direction="row"
            key={file.id}
            spacing={1}
            sx={{ alignItems: 'center' }}
          >
            <Typography
              component="a"
              href={fileDownloadUrl(file.id)}
              variant="body2"
            >
              {file.filename}
            </Typography>
            <FileNotes file={file} />
          </Stack>
        ))}
      </Stack>
    );
  }

  if (
    attribute.value_type === attributeValueTypes.json &&
    value !== null &&
    value !== undefined
  ) {
    return compact ? (
      <JsonInline noWrap value={value} />
    ) : (
      <JsonBlock value={value} />
    );
  }

  if (
    attribute.value_type === attributeValueTypes.boolean &&
    value !== null &&
    value !== undefined &&
    !compact
  ) {
    return (
      <Chip
        color={value ? 'success' : 'default'}
        label={formatAttributeValue(attribute, value)}
        size="small"
        // Fits its label instead of stretching across a column layout.
        sx={{ alignSelf: 'flex-start' }}
      />
    );
  }
  return (
    <Typography
      color={
        value === null || value === undefined ? 'text.secondary' : undefined
      }
      variant="body2"
    >
      <AttributeValueText attribute={attribute} value={value} />
    </Typography>
  );
};

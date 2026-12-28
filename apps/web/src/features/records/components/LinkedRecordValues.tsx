import { Stack, Typography } from '@mui/material';
import { useTranslation } from 'react-i18next';
import { isUnavailable } from '../../../api/queryRetries';
import { RecordView } from '../../views/components/RecordView';
import { recordHeadingComponentId } from '../../views/components/blocks/RecordHeadingDefinition';
import { VIEW_FIELD_ROW_SPACING } from '../../views/constants';
import { RelatedRecordPreviewContext } from '../linkedRecord';
import { headingEditableAttributes } from '../recordFormAttributes';
import { useResolvedRecordPreview } from '../useRecordContexts';
import { useRecordBlueprintRevision } from '../useRecordPreviewData';
import { LinkedRecordSkeleton } from './LinkedRecordSkeleton';

/** A linked record's saved values, read-only and in the given context. */
export const LinkedRecordValues = ({
  contextId,
  recordId,
}: {
  contextId: string;
  recordId: string;
}) => {
  const { t } = useTranslation();
  const resolved = useResolvedRecordPreview(recordId, contextId);
  const blueprint = useRecordBlueprintRevision(resolved.data?.record);
  if (isUnavailable(resolved) || isUnavailable(blueprint))
    return (
      <Typography color="textSecondary" variant="body2">
        {t('records.relatedRecordUnavailable')}
      </Typography>
    );
  if (!resolved.data || !blueprint.data) return <LinkedRecordSkeleton />;
  const view = blueprint.data.blueprint.views.detail;
  // The heading's fields, such as a name, lead as rows: a big heading would
  // outweigh the field the preview opens from.
  const headingAttributes = headingEditableAttributes(
    blueprint.data.attributes,
    view,
  );
  const shared = {
    contextId,
    readOnly: true,
    recordId,
    singleColumn: true,
    suffixValues: resolved.data.suffix_values,
    values: resolved.data.values,
  };
  return (
    // Its own relationships show as links, so previews never nest.
    <RelatedRecordPreviewContext.Provider value={null}>
      <Stack spacing={VIEW_FIELD_ROW_SPACING}>
        {headingAttributes.length > 0 && (
          <RecordView {...shared} attributes={headingAttributes} />
        )}
        <RecordView
          {...shared}
          attributes={blueprint.data.attributes}
          contextId={contextId}
          fallbackVisibilityScope="detail"
          skipComponentId={recordHeadingComponentId}
          view={view}
        />
      </Stack>
    </RelatedRecordPreviewContext.Provider>
  );
};

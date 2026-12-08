import { Box, Stack } from '@mui/material';
import { useQuery } from '@tanstack/react-query';
import { EyeIcon } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { compactIconSize } from '../../components/iconSizes';
import type { AttributeContext } from '../contexts/api';
import { RecordContextPicker } from '../records/components/RecordContextPicker';
import { RelationshipAutocomplete } from '../records/components/RelationshipAutocomplete';
import { useRelationshipSelectionLabels } from '../records/components/useRelationshipSelectionLabels';
import { blueprintByCodeOptions } from '../records/queryOptions';

/** Room for a record's label beside the context picker. */
const recordSearchBasis = '16rem';

/**
 * Chooses an existing record of the previewed blueprint, by searching or in
 * an Explorer tab as relationship fields do, and the context its values are
 * seen from. A blueprint that has never been published has no records.
 */
export const PreviewRecordPicker = ({
  blueprintCode,
  contextId,
  contexts,
  onContextChange,
  onRecordChange,
  recordId,
}: {
  blueprintCode: string;
  contextId: string;
  contexts: readonly AttributeContext[];
  onContextChange: (contextId: string) => void;
  onRecordChange: (recordId: string | undefined) => void;
  recordId: string | undefined;
}) => {
  const { t } = useTranslation();
  const published = useQuery({
    ...blueprintByCodeOptions(blueprintCode),
    retry: false,
  });
  const selectedIds = recordId ? [recordId] : [];
  const labels = useRelationshipSelectionLabels(selectedIds);
  const unpublished = !published.isPending && !published.data;
  return (
    <Stack
      direction="row"
      spacing={1}
      sx={{ alignItems: 'flex-start', flexWrap: 'wrap', mt: 1 }}
      useFlexGap
    >
      <Box sx={{ flex: `1 1 ${recordSearchBasis}`, minWidth: 0 }}>
        <RelationshipAutocomplete
          blueprintName={() => blueprintCode}
          compact
          disabled={!published.data}
          helperText={
            unpublished ? t('blueprints.previewRecord.unpublished') : undefined
          }
          label={t('blueprints.previewRecord.label')}
          labels={labels}
          multiple={false}
          onChange={([id]) => onRecordChange(id)}
          startIcon={<EyeIcon aria-hidden size={compactIconSize} />}
          targets={[blueprintCode]}
          value={selectedIds}
        />
      </Box>
      {recordId && (
        <RecordContextPicker
          contexts={contexts}
          onChange={onContextChange}
          value={contextId}
        />
      )}
    </Stack>
  );
};

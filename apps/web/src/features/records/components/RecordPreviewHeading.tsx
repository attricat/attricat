import type { ComponentProps } from 'react';
import type { BlueprintWithAttributes } from '../api';
import { Box, Typography } from '@mui/material';
import { useTranslation } from 'react-i18next';
import { BlueprintLink } from '../../blueprints/BlueprintLink';
import { lexiconText } from '../../lexicon/lexicon';
import { RecordHeading } from './RecordHeading';
import { visibleSystemTags } from '../systemTags';
import { SystemTagChips } from './SystemTagChips';

/** The record's heading fields and system tags, above its tabs. */
export const RecordPreviewHeading = ({
  blueprint,
  compact,
  contextId,
  recordId,
  systemTags,
  values,
}: {
  blueprint: BlueprintWithAttributes;
  compact: boolean;
  contextId: string | undefined;
  recordId: string;
  systemTags: string[];
  values: ComponentProps<typeof RecordHeading>['values'];
}) => {
  const { t } = useTranslation();
  return (
    <Box>
      {/* Names the kind of record; a full page names it in its
          header's eyebrow instead. */}
      {compact && (
        <Typography color="primary" component="p" variant="overline">
          <BlueprintLink
            blueprint={blueprint.blueprint}
            style={{ textDecoration: 'none' }}
          />
        </Typography>
      )}
      <RecordHeading
        attributes={blueprint.attributes}
        blueprint={{
          code: blueprint.blueprint.code,
          color: blueprint.blueprint.color,
          name: lexiconText(blueprint.blueprint.name),
        }}
        compact={compact}
        contextId={contextId}
        recordId={recordId}
        values={values}
        view={blueprint.blueprint.views.detail}
      />
      {visibleSystemTags(systemTags).length > 0 && (
        <Box
          aria-label={t('records.systemAnnotations.tags')}
          role="group"
          sx={{ mt: 1 }}
        >
          <SystemTagChips tags={systemTags} />
        </Box>
      )}
    </Box>
  );
};

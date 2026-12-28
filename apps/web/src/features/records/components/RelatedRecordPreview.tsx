import { Box, Button, Collapse, useTheme } from '@mui/material';
import { ChevronDownIcon } from 'lucide-react';
import { Suspense } from 'react';
import { useTranslation } from 'react-i18next';
import { compactIconSize } from '../../../components/iconSizes';
import type { RelatedRecordPreviewState } from '../linkedRecord';
import { lazyComponent } from '../../../components/lazyComponent';
import { LinkedRecordSkeleton } from './LinkedRecordSkeleton';
import { quietOutlinedActionButtonSx } from '../../../components/CompactOutlinedActionButton';

/** The rule along the leading edge of a linked record's preview, in pixels. */
const previewRuleWidth = 2;

// The record view brings every field editor. Values are shown in many places
// that never open a linked record, such as the Explorer's table.
const LinkedRecordValues = lazyComponent(
  () => import('./LinkedRecordValues'),
  'LinkedRecordValues',
);

/** Opens or closes the linked record's details, at the end of its row. */
export const RelatedRecordPreviewToggle = ({
  label,
  preview,
}: {
  label: string;
  preview: RelatedRecordPreviewState;
}) => {
  const { t } = useTranslation();
  const { transitions } = useTheme();
  // A worded button beside the pill: an icon alone at the field's edge read
  // as the field's own dropdown arrow and was easy to miss.
  return (
    <Button
      aria-controls={preview.detailsId}
      aria-expanded={preview.expanded}
      aria-label={t(
        preview.expanded
          ? 'records.hideRelatedRecordPreview'
          : 'records.relatedRecordPreview',
        { record: label },
      )}
      color="inherit"
      endIcon={
        <ChevronDownIcon
          size={compactIconSize}
          style={{
            transform: preview.expanded ? 'rotate(180deg)' : undefined,
            transition: transitions.create('transform', {
              duration: transitions.duration.shortest,
            }),
          }}
        />
      }
      onClick={preview.toggle}
      size="small"
      sx={{
        ...quietOutlinedActionButtonSx,
        '& .MuiButton-endIcon': { ml: 0.5 },
      }}
    >
      {t(
        preview.expanded
          ? 'records.hideRecordDetails'
          : 'records.showRecordDetails',
      )}
    </Button>
  );
};

/**
 * The saved values of the record a single relationship links to, read-only
 * and in the same context, below its pill within the field.
 */
export const RelatedRecordPreviewDetails = ({
  label,
  preview,
}: {
  label: string;
  preview: RelatedRecordPreviewState;
}) => {
  const { t } = useTranslation();
  return (
    <Collapse in={preview.expanded} unmountOnExit>
      <Box
        aria-label={t('records.relatedRecordPreview', { record: label })}
        id={preview.detailsId}
        role="region"
        sx={{
          // An inset with a rule on its leading edge sets the linked record's
          // fields apart from the fields of the record that links to it.
          bgcolor: 'background.inset',
          borderBottomRightRadius: 1,
          borderLeftColor: 'divider',
          borderLeftStyle: 'solid',
          borderLeftWidth: previewRuleWidth,
          borderTopRightRadius: 1,
          // A disabled field fades its text; the linked record is still
          // content. Each element takes its own colour back, so labels stay
          // secondary rather than inheriting one resolved fill.
          color: 'text.primary',
          mt: 1.5,
          pl: 2,
          pr: 1.5,
          py: 1.5,
          '&, & *': { WebkitTextFillColor: 'currentcolor' },
        }}
      >
        <Suspense fallback={<LinkedRecordSkeleton />}>
          <LinkedRecordValues
            contextId={preview.contextId}
            recordId={preview.recordId}
          />
        </Suspense>
      </Box>
    </Collapse>
  );
};

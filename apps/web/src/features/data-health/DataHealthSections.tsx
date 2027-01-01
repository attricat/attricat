import { ChevronDownIcon } from 'lucide-react';
import type { ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import {
  Accordion,
  AccordionDetails,
  AccordionSummary,
  Box,
  Paper,
  Stack,
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableRow,
  Typography,
} from '@mui/material';
import type { UseQueryResult } from '@tanstack/react-query';
import { BlueprintLabel } from './BlueprintLabel';
import { freshnessBandTranslationKeys } from './constants';
import { formatBytes } from '../../components/formatBytes';
import { useNumberFormat } from '../../numbers/useNumberFormat';
import { Timestamp } from '../../time/Timestamp';
import { ApiErrorAlert } from '../../components/ApiErrorAlert';
import type {
  BlueprintHealth,
  CompletenessHealth,
  ContextHealth,
  FreshnessBand,
  RelationshipHealth,
  StorageHealth,
} from './schemas';

type SectionProps<T> = { query: UseQueryResult<T[]> };

export const StorageSection = ({ query }: SectionProps<StorageHealth>) => {
  const { t } = useTranslation();
  // The API reports no table sizes to a workspace, since PostgreSQL measures
  // them across every workspace; an empty section would only show headers.
  if (query.isSuccess && !query.data.length) return null;

  return (
    <Paper sx={{ mt: 4, p: 2 }}>
      <Typography component="h2" variant="h5">
        {t('dataHealth.storage')}
      </Typography>
      <ApiErrorAlert error={query.error} />
      <Table size="small">
        <TableHead>
          <TableRow>
            <TableCell>{t('dataHealth.table')}</TableCell>
            <TableCell align="right">{t('dataHealth.totalSize')}</TableCell>
          </TableRow>
        </TableHead>
        <TableBody>
          {(query.data ?? []).map((item) => (
            <TableRow key={item.table}>
              <TableCell>{item.table}</TableCell>
              <TableCell align="right">{formatBytes(item.bytes)}</TableCell>
            </TableRow>
          ))}
        </TableBody>
      </Table>
    </Paper>
  );
};

export const BlueprintHealthSection = ({
  query,
}: SectionProps<BlueprintHealth>) => {
  const { t } = useTranslation();
  const number = useNumberFormat();

  return (
    <Paper sx={{ mt: 4, overflowX: 'auto' }}>
      <Box sx={{ p: 2 }}>
        <Typography component="h2" variant="h5">
          {t('dataHealth.blueprintHealth')}
        </Typography>
      </Box>
      <ApiErrorAlert error={query.error} />
      <Table size="small">
        <TableHead>
          <TableRow>
            <TableCell>{t('dataHealth.blueprint')}</TableCell>
            <TableCell>{t('dataHealth.records')}</TableCell>
            <TableCell>{t('dataHealth.outdated')}</TableCell>
            <TableCell>{t('dataHealth.stale')}</TableCell>
            <TableCell>{t('dataHealth.oldestUpdate')}</TableCell>
          </TableRow>
        </TableHead>
        <TableBody>
          {(query.data ?? []).map((blueprint) => (
            <TableRow key={blueprint.code}>
              <TableCell>
                <BlueprintLabel
                  code={blueprint.code}
                  currentVersion={blueprint.current_version}
                  id={blueprint.id}
                  name={blueprint.name}
                  outdatedRecords={blueprint.outdated_records}
                />
              </TableCell>
              <TableCell>{number.format(blueprint.active_records)}</TableCell>
              <TableCell>{number.format(blueprint.outdated_records)}</TableCell>
              <TableCell>{number.format(blueprint.stale_records)}</TableCell>
              <TableCell>
                <Timestamp
                  fallback={t('dataHealth.never')}
                  style="date"
                  value={blueprint.oldest_updated_at}
                />
              </TableCell>
            </TableRow>
          ))}
        </TableBody>
      </Table>
    </Paper>
  );
};

export const FreshnessSection = ({ query }: SectionProps<FreshnessBand>) => {
  const { t } = useTranslation();
  const number = useNumberFormat();

  return (
    <Paper sx={{ mt: 4, p: 2 }}>
      <Typography component="h2" variant="h5">
        {t('dataHealth.freshnessDistribution')}
      </Typography>
      <ApiErrorAlert error={query.error} />
      <Stack direction="row" spacing={3} sx={{ mt: 2 }}>
        {(query.data ?? []).map((band) => (
          <Box key={band.label}>
            <Typography component="p" variant="h5">
              {number.format(band.records)}
            </Typography>
            <Typography color="textSecondary" variant="body2">
              {t(freshnessBandTranslationKeys[band.label] ?? '', {
                defaultValue: band.label,
              })}
            </Typography>
          </Box>
        ))}
      </Stack>
    </Paper>
  );
};

const LazyAccordion = ({
  children,
  onExpandedChange,
  sx,
  title,
}: {
  children: ReactNode;
  onExpandedChange: (expanded: boolean) => void;
  sx?: { mt: number };
  title: string;
}) => (
  <Accordion
    onChange={(_, expanded) => onExpandedChange(expanded)}
    slotProps={{ heading: { component: 'h2' } }}
    sx={sx}
  >
    <AccordionSummary expandIcon={<ChevronDownIcon />}>
      <Typography component="span" variant="h5">
        {title}
      </Typography>
    </AccordionSummary>
    <AccordionDetails>{children}</AccordionDetails>
  </Accordion>
);

type AccordionProps<T> = SectionProps<T> & {
  onExpandedChange: (expanded: boolean) => void;
};

export const CompletenessSection = ({
  onExpandedChange,
  query,
}: AccordionProps<CompletenessHealth>) => {
  const { t } = useTranslation();
  const number = useNumberFormat();

  return (
    <LazyAccordion
      onExpandedChange={onExpandedChange}
      sx={{ mt: 4 }}
      title={t('dataHealth.defaultCompleteness')}
    >
      <Typography color="textSecondary" sx={{ mb: 2 }}>
        {t('dataHealth.completenessDescription')}
      </Typography>
      <ApiErrorAlert error={query.error} />
      <Table size="small">
        <TableHead>
          <TableRow>
            <TableCell>{t('dataHealth.blueprint')}</TableCell>
            <TableCell>{t('dataHealth.activeRecords')}</TableCell>
            <TableCell>{t('dataHealth.defaultComplete')}</TableCell>
          </TableRow>
        </TableHead>
        <TableBody>
          {(query.data ?? []).map((item) => (
            <TableRow key={item.code}>
              <TableCell>
                <BlueprintLabel
                  code={item.code}
                  currentVersion={item.current_version}
                  id={item.id}
                  name={item.name}
                  outdatedRecords={item.outdated_records}
                />
              </TableCell>
              <TableCell>{number.format(item.active_records)}</TableCell>
              <TableCell>
                {number.format(item.default_complete_records)}
              </TableCell>
            </TableRow>
          ))}
        </TableBody>
      </Table>
    </LazyAccordion>
  );
};

export const ContextCoverageSection = ({
  onExpandedChange,
  query,
}: AccordionProps<ContextHealth>) => {
  const { t } = useTranslation();
  const number = useNumberFormat();

  return (
    <LazyAccordion
      onExpandedChange={onExpandedChange}
      title={t('dataHealth.contextCoverage')}
    >
      <ApiErrorAlert error={query.error} />
      <Table size="small">
        <TableHead>
          <TableRow>
            <TableCell>{t('dataHealth.context')}</TableCell>
            <TableCell>{t('dataHealth.recordsWithDirectValues')}</TableCell>
            <TableCell>{t('dataHealth.currentDirectValues')}</TableCell>
          </TableRow>
        </TableHead>
        <TableBody>
          {(query.data ?? []).map((item) => (
            <TableRow key={item.code}>
              <TableCell>{item.code}</TableCell>
              <TableCell>{number.format(item.direct_records)}</TableCell>
              <TableCell>{number.format(item.direct_values)}</TableCell>
            </TableRow>
          ))}
        </TableBody>
      </Table>
    </LazyAccordion>
  );
};

export const RelationshipIntegritySection = ({
  onExpandedChange,
  query,
}: AccordionProps<RelationshipHealth>) => {
  const { t } = useTranslation();
  const number = useNumberFormat();

  return (
    <LazyAccordion
      onExpandedChange={onExpandedChange}
      title={t('dataHealth.relationshipIntegrity')}
    >
      <ApiErrorAlert error={query.error} />
      <Table size="small">
        <TableHead>
          <TableRow>
            <TableCell>{t('dataHealth.source')}</TableCell>
            <TableCell>{t('dataHealth.attribute')}</TableCell>
            <TableCell>{t('dataHealth.activeEdges')}</TableCell>
            <TableCell>{t('dataHealth.deletedRelationshipTargets')}</TableCell>
          </TableRow>
        </TableHead>
        <TableBody>
          {(query.data ?? []).map((item) => (
            <TableRow key={`${item.source_blueprint}-${item.attribute_code}`}>
              <TableCell>{item.source_blueprint}</TableCell>
              <TableCell>{item.attribute_code}</TableCell>
              <TableCell>{number.format(item.active_edges)}</TableCell>
              <TableCell>{number.format(item.deleted_targets)}</TableCell>
            </TableRow>
          ))}
        </TableBody>
      </Table>
    </LazyAccordion>
  );
};

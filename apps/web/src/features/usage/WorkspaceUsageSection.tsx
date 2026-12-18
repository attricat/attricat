import { useQuery } from '@tanstack/react-query';
import { Alert, LinearProgress, Stack, Typography } from '@mui/material';
import type { LucideIcon } from 'lucide-react';
import { Trans, useTranslation } from 'react-i18next';
import { ApiErrorAlert } from '../../components/ApiErrorAlert';
import { Detail, DetailList } from '../../components/DetailList';
import { LoadingState } from '../../components/LoadingState';
import { SectionPaper } from '../../components/SectionPaper';
import { StatusChip } from '../../components/StatusChip';
import { compactIconSize } from '../../components/iconSizes';
import { FileStorageIcon, RecordIcon } from '../../components/systemIcons';
import { Timestamp } from '../../time/Timestamp';
import { usageMeters, usageStates, type UsageMeterCode } from './constants';
import { workspaceUsageOptions } from './queryOptions';
import type { MeterUsage } from './schemas';
import {
  formatUsageAmount,
  usageBarColor,
  usagePercent,
  usageStateStyles,
} from './usageDisplay';

const meterIcons: Record<UsageMeterCode, LucideIcon> = {
  [usageMeters.records]: RecordIcon,
  [usageMeters.files]: FileStorageIcon,
};

const MeterSection = ({
  meter,
  usage,
}: {
  meter: UsageMeterCode;
  usage: MeterUsage;
}) => {
  const { t } = useTranslation();
  const Icon = meterIcons[meter];
  const titleId = `usage-${meter}-title`;
  const used = formatUsageAmount(meter, usage.used);
  const limited = usage.limit !== null;
  return (
    <SectionPaper aria-labelledby={titleId}>
      <Stack spacing={2}>
        <Stack
          direction="row"
          spacing={1.5}
          sx={{ alignItems: 'center', flexWrap: 'wrap', rowGap: 1 }}
        >
          <Icon aria-hidden size={compactIconSize} />
          <Typography component="h2" id={titleId} variant="h6">
            {t(`usage.meters.${meter}.title`)}
          </Typography>
          <StatusChip
            label={
              limited ? t(`usage.states.${usage.state}`) : t('usage.unlimited')
            }
            size="small"
            style={usageStateStyles[usage.state]}
          />
        </Stack>
        <Typography>
          {usage.limit === null
            ? t('usage.usedUnlimited', { used })
            : t('usage.usedOfLimit', {
                limit: formatUsageAmount(meter, usage.limit),
                used,
              })}
        </Typography>
        {limited && (
          <LinearProgress
            aria-label={t(`usage.meters.${meter}.bar`)}
            color={usageBarColor(usage.state)}
            value={usagePercent(usage)}
            variant="determinate"
          />
        )}
        {usage.state === usageStates.blocked && (
          <Alert severity="error">{t(`usage.meters.${meter}.blocked`)}</Alert>
        )}
        {usage.state === usageStates.overLimit && (
          <Alert severity="warning">
            {t(`usage.meters.${meter}.overLimit`)}
          </Alert>
        )}
        {limited && (
          <DetailList>
            <Detail label={t('usage.limit')}>
              {formatUsageAmount(meter, usage.limit ?? 0)}
            </Detail>
            {usage.allowed !== null && usage.allowed !== usage.limit && (
              <Detail label={t('usage.allowedNow')}>
                {formatUsageAmount(meter, usage.allowed)}
              </Detail>
            )}
            {usage.exceeded_at && (
              <Detail label={t('usage.exceededAt')}>
                <Timestamp value={usage.exceeded_at} />
              </Detail>
            )}
            {usage.grace_ends_at && (
              <Detail label={t('usage.graceEndsAt')}>
                <Timestamp value={usage.grace_ends_at} />
              </Detail>
            )}
          </DetailList>
        )}
        <Typography color="textSecondary" variant="body2">
          {t(`usage.meters.${meter}.counts`)}
        </Typography>
      </Stack>
    </SectionPaper>
  );
};

/** Records and stored files against the limits the deployment sets. */
export const WorkspaceUsageSection = () => {
  const { t } = useTranslation();
  const usage = useQuery(workspaceUsageOptions());
  return (
    <>
      <Typography color="textSecondary" sx={{ mt: 3 }}>
        {t('usage.description')}
      </Typography>
      <ApiErrorAlert error={usage.error} />
      {usage.isPending && <LoadingState>{t('usage.loading')}</LoadingState>}
      {usage.data && (
        <>
          <MeterSection
            meter={usageMeters.records}
            usage={usage.data.records}
          />
          <MeterSection meter={usageMeters.files} usage={usage.data.files} />
          {usage.data.reconciled_at && (
            <Typography color="textSecondary" sx={{ mt: 2 }} variant="body2">
              <Trans
                components={{
                  timestamp: <Timestamp value={usage.data.reconciled_at} />,
                }}
                i18nKey="usage.reconciledAt"
              />
            </Typography>
          )}
        </>
      )}
    </>
  );
};

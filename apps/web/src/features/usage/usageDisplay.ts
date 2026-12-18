import { CircleCheckIcon, OctagonXIcon, TriangleAlertIcon } from 'lucide-react';
import type { StatusChipStyle } from '../../components/StatusChip';
import { formatBytes } from '../../components/formatBytes';
import { formatNumber } from '../../numbers/numberFormat';
import {
  fullUsagePercent,
  usageMeters,
  usageStates,
  type UsageMeterCode,
  type UsageStateCode,
} from './constants';
import type { MeterUsage, WorkspaceUsage } from './schemas';

/** How each state shows: semantic colour, with an icon and a label too. */
export const usageStateStyles: Record<UsageStateCode, StatusChipStyle> = {
  [usageStates.ok]: { color: 'success', icon: CircleCheckIcon },
  [usageStates.warning]: { color: 'warning', icon: TriangleAlertIcon },
  [usageStates.overLimit]: { color: 'warning', icon: TriangleAlertIcon },
  [usageStates.blocked]: { color: 'error', icon: OctagonXIcon },
};

/** The progress bar colour of a state. */
export const usageBarColor = (state: UsageStateCode) =>
  state === usageStates.blocked
    ? 'error'
    : state === usageStates.ok
      ? 'primary'
      : 'warning';

/** How much of its limit a meter uses, as a bar's value from 0 to 100. */
export const usagePercent = ({ used, limit }: MeterUsage) => {
  if (limit === null) return 0;
  if (limit === 0) return fullUsagePercent;
  return Math.min((used / limit) * fullUsagePercent, fullUsagePercent);
};

/** An amount of a meter in the person's format: a count, or a file size. */
export const formatUsageAmount = (meter: UsageMeterCode, amount: number) =>
  meter === usageMeters.files
    ? formatBytes(amount)
    : formatNumber(amount, { style: 'count' });

const stateRank: Record<UsageStateCode, number> = {
  [usageStates.ok]: 0,
  [usageStates.warning]: 1,
  [usageStates.overLimit]: 2,
  [usageStates.blocked]: 3,
};

/** The meters that need attention, the most urgent first. */
export const meterAlerts = (usage: WorkspaceUsage) =>
  [usageMeters.records, usageMeters.files]
    .map((meter) => ({ meter, usage: usage[meter] }))
    .filter(({ usage }) => usage.state !== usageStates.ok)
    .sort((a, b) => stateRank[b.usage.state] - stateRank[a.usage.state]);

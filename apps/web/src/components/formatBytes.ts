import { formatNumber } from '../numbers/numberFormat';

const bytesPerKilobyte = 1_024;
const byteDisplayPrecision = 1;
const byteUnits = ['KB', 'MB', 'GB', 'TB'] as const;

export const formatBytes = (bytes: number) => {
  if (bytes < bytesPerKilobyte) return `${bytes} B`;
  const unit = Math.min(
    Math.floor(Math.log(bytes) / Math.log(bytesPerKilobyte)),
    byteUnits.length,
  );
  const amount = formatNumber(bytes / bytesPerKilobyte ** unit, {
    precision: byteDisplayPrecision,
  });
  return `${amount} ${byteUnits[unit - 1]}`;
};

import { zonedHour } from '../../time/instantFormat';
import {
  afternoonStartHour,
  eveningStartHour,
  morningStartHour,
} from './constants';

export const dayPeriods = {
  morning: 'morning',
  afternoon: 'afternoon',
  evening: 'evening',
} as const;
export type DayPeriod = (typeof dayPeriods)[keyof typeof dayPeriods];

/** The part of the day `now` falls in, on the clock of `timeZone`. */
export const dayPeriod = (now: Date, timeZone: string): DayPeriod => {
  const hour = zonedHour(now, timeZone);
  if (hour >= morningStartHour && hour < afternoonStartHour)
    return dayPeriods.morning;
  if (hour >= afternoonStartHour && hour < eveningStartHour)
    return dayPeriods.afternoon;
  return dayPeriods.evening;
};

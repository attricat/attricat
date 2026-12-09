import { useQueryClient } from '@tanstack/react-query';
import { useEffect, useRef } from 'react';
import { usePageVisible } from '../../components/usePageVisible';
import { recordEventsUrl } from './api';
import { RECORD_CHANGE_BATCH_DELAY_MS, recordStreamEvents } from './constants';
import { invalidateRecord } from './invalidateRecord';
import { recordChangeEventSchema } from './schemas';

const parseEventData = (data: unknown): unknown => {
  try {
    return JSON.parse(String(data));
  } catch {
    return undefined;
  }
};

/**
 * Keeps an open record current while it changes elsewhere: another editor,
 * a rule, or an extension that recalculates fields after a save. Whenever the
 * server reports a version other than `updatedAt`, the record is read again;
 * the fields then show the new values, except those with changes still to be
 * saved here.
 *
 * The stream is open only while the page is visible: a hidden page refetches
 * when it is shown again. A refused or broken stream is not reported, since
 * the page still refetches on focus as before.
 */
export const useRecordLiveUpdates = (
  recordId: string,
  updatedAt: string | undefined,
) => {
  const client = useQueryClient();
  const visible = usePageVisible();
  // The version on screen, read when an event arrives; a new version must
  // not reopen the stream.
  const known = useRef(updatedAt);
  useEffect(() => {
    known.current = updatedAt;
  }, [updatedAt]);
  const loaded = updatedAt !== undefined;

  useEffect(() => {
    if (!loaded || !visible || typeof EventSource === 'undefined') return;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const refresh = () => {
      if (timer !== undefined) return;
      timer = setTimeout(() => {
        timer = undefined;
        void invalidateRecord(client, recordId);
      }, RECORD_CHANGE_BATCH_DELAY_MS);
    };
    const source = new EventSource(recordEventsUrl(recordId));
    source.addEventListener(
      recordStreamEvents.changed,
      (event: MessageEvent) => {
        const change = recordChangeEventSchema.safeParse(
          parseEventData(event.data),
        );
        // The first event reports the version the page already shows.
        if (change.success && change.data.updated_at !== known.current)
          refresh();
      },
    );
    source.addEventListener(recordStreamEvents.deleted, () => {
      source.close();
      refresh();
    });
    return () => {
      clearTimeout(timer);
      source.close();
    };
  }, [client, loaded, recordId, visible]);
};

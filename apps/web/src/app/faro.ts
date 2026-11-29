import {
  getWebInstrumentations,
  initializeFaro,
  type TransportItem,
} from '@grafana/faro-web-sdk';
import type { FaroClientConfig } from './clientConfig';

/** The application name dashboards and alerts filter on. */
export const faroAppName = 'attricat-web';

const urlLike = /^(https?:\/\/|\/)/;

/**
 * Keeps a URL's origin and path only. Query strings and fragments can hold
 * search text and filter values, which must not leave the browser.
 */
export const withoutQuery = (value: string): string => {
  if (!urlLike.test(value)) return value;
  try {
    const url = new URL(value, window.location.origin);
    return `${url.origin}${url.pathname}`;
  } catch {
    return value;
  }
};

type ScrubbablePayload = {
  attributes?: Record<string, unknown>;
  stacktrace?: { frames?: { filename?: string }[] };
};

/**
 * Strips queries from the page URL, URL-valued event attributes and the file
 * names of stack frames, where code run from the page names the page itself.
 */
export const scrubItem = (item: TransportItem): TransportItem => {
  const page = item.meta.page;
  const meta =
    page?.url === undefined
      ? item.meta
      : { ...item.meta, page: { ...page, url: withoutQuery(page.url) } };
  const payload = item.payload as ScrubbablePayload;
  const scrubbed: ScrubbablePayload = { ...payload };
  if (payload.attributes !== undefined)
    scrubbed.attributes = Object.fromEntries(
      Object.entries(payload.attributes).map(([key, value]) => [
        key,
        typeof value === 'string' ? withoutQuery(value) : value,
      ]),
    );
  if (payload.stacktrace?.frames !== undefined)
    scrubbed.stacktrace = {
      ...payload.stacktrace,
      frames: payload.stacktrace.frames.map((frame) =>
        frame.filename === undefined
          ? frame
          : { ...frame, filename: withoutQuery(frame.filename) },
      ),
    };
  return {
    ...item,
    meta,
    payload: scrubbed as TransportItem['payload'],
  };
};

type ViewSource = {
  /** Calls `listener` after each navigation settles; returns an unsubscribe. */
  subscribe: (event: 'onResolved', listener: () => void) => () => void;
  /** The template of the route now shown, such as `/records/$recordId`. */
  currentRoute: () => string | undefined;
};

/**
 * Reports errors, web vitals and page timings to the deployment's Faro
 * collector. Views are named by route template, never by a record's ID.
 */
export const startFaro = (config: FaroClientConfig, views: ViewSource) => {
  const faro = initializeFaro({
    url: config.url,
    app: {
      name: faroAppName,
      version: config.version,
      ...(config.environment === null
        ? {}
        : { environment: config.environment }),
    },
    // Console output can echo values people entered; errors still reach
    // Faro through its error instrumentation.
    instrumentations: getWebInstrumentations({ captureConsole: false }),
    beforeSend: scrubItem,
  });
  const setView = () => {
    const name = views.currentRoute();
    if (name !== undefined) faro.api.setView({ name });
  };
  setView();
  return views.subscribe('onResolved', setView);
};

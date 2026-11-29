// @vitest-environment jsdom
import type { TransportItem } from '@grafana/faro-web-sdk';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { faroAppName, scrubItem, startFaro, withoutQuery } from './faro';

const sdk = vi.hoisted(() => ({
  initializeFaro: vi.fn(),
  setView: vi.fn(),
}));

vi.mock('@grafana/faro-web-sdk', () => ({
  getWebInstrumentations: (options: unknown) => [{ options }],
  initializeFaro: sdk.initializeFaro,
}));

const item = (url: string, attributes?: Record<string, string>) =>
  ({
    type: 'event',
    meta: { page: { id: 'page', url } },
    payload: { name: 'faro.performance.resource', attributes },
  }) as unknown as TransportItem;

describe('withoutQuery', () => {
  it('keeps only the origin and path of URLs', () => {
    expect(withoutQuery('https://catalog.example.test/?query=secret#x')).toBe(
      'https://catalog.example.test/',
    );
    expect(withoutQuery('/api/v1/records?search=secret')).toBe(
      `${window.location.origin}/api/v1/records`,
    );
  });

  it('leaves values that are not URLs alone', () => {
    expect(withoutQuery('200')).toBe('200');
    expect(withoutQuery('script')).toBe('script');
  });
});

describe('scrubItem', () => {
  it('drops queries from the page URL and URL-valued attributes', () => {
    const scrubbed = scrubItem(
      item('https://catalog.example.test/?blueprint=a&query=secret', {
        name: 'https://catalog.example.test/api/v1/search?q=secret',
        initiatorType: 'fetch',
      }),
    );

    expect(scrubbed.meta.page?.url).toBe('https://catalog.example.test/');
    expect(
      (scrubbed.payload as { attributes: Record<string, string> }).attributes,
    ).toEqual({
      name: 'https://catalog.example.test/api/v1/search',
      initiatorType: 'fetch',
    });
  });
});

describe('scrubItem on exceptions', () => {
  it('drops queries and fragments from stack frame file names', () => {
    const scrubbed = scrubItem({
      type: 'exception',
      meta: { page: { url: 'https://catalog.example.test/records/1#x' } },
      payload: {
        type: 'Error',
        value: 'boom',
        stacktrace: {
          frames: [
            {
              filename: 'https://catalog.example.test/?query=secret#x',
              function: 'eval',
            },
            { function: 'native' },
          ],
        },
      },
    } as unknown as TransportItem);

    expect(
      (scrubbed.payload as { stacktrace: { frames: unknown[] } }).stacktrace
        .frames,
    ).toEqual([
      { filename: 'https://catalog.example.test/', function: 'eval' },
      { function: 'native' },
    ]);
    expect(scrubbed.meta.page?.url).toBe(
      'https://catalog.example.test/records/1',
    );
  });
});

describe('startFaro', () => {
  beforeEach(() => {
    sdk.initializeFaro.mockReset();
    sdk.setView.mockReset();
    sdk.initializeFaro.mockReturnValue({ api: { setView: sdk.setView } });
  });

  it('reports to the collector without console output, and names views by route', () => {
    let notify = () => {};
    let route = '/';
    startFaro(
      {
        url: 'https://faro.example.test/collect/key',
        environment: 'staging',
        version: '1.16.0',
      },
      {
        subscribe: (_, listener) => {
          notify = listener;
          return () => {};
        },
        currentRoute: () => route,
      },
    );

    expect(sdk.initializeFaro).toHaveBeenCalledWith(
      expect.objectContaining({
        url: 'https://faro.example.test/collect/key',
        app: { name: faroAppName, version: '1.16.0', environment: 'staging' },
        instrumentations: [{ options: { captureConsole: false } }],
        beforeSend: scrubItem,
      }),
    );
    expect(sdk.setView).toHaveBeenLastCalledWith({ name: '/' });

    route = '/records/$recordId';
    notify();
    expect(sdk.setView).toHaveBeenLastCalledWith({
      name: '/records/$recordId',
    });
  });

  it('leaves out an unset environment', () => {
    startFaro(
      {
        url: 'https://faro.example.test/collect/key',
        environment: null,
        version: '1.16.0',
      },
      { subscribe: () => () => {}, currentRoute: () => undefined },
    );

    expect(sdk.initializeFaro.mock.calls[0][0].app).toEqual({
      name: faroAppName,
      version: '1.16.0',
    });
    expect(sdk.setView).not.toHaveBeenCalled();
  });
});

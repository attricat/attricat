import { z } from 'zod';
import i18n from 'i18next';
import { apiFetch, csrfHeader, csrfToken } from './fetch';
import { httpStatus, isSuccessStatus } from './httpStatus';

const apiErrorSchema = z.object({
  error: z.object({
    code: z.string(),
    message: z.string(),
    details: z.unknown().optional(),
  }),
});

export class ApiRequestError extends Error {
  status: number;
  code?: string;
  /** Endpoint-specific `error.details`; validate it at the feature boundary. */
  details?: unknown;

  constructor(
    status: number,
    message: string,
    code?: string,
    details?: unknown,
  ) {
    super(message);
    this.name = 'ApiRequestError';
    this.status = status;
    this.code = code;
    this.details = details;
  }
}

const apiRequestError = (
  status: number,
  body: unknown,
  fallbackMessage = i18n.t('errors.requestFailed', { status }),
) => {
  const error = apiErrorSchema.safeParse(body);
  return new ApiRequestError(
    status,
    // The wire message itself; errorMessage translates the resulting error.
    // eslint-disable-next-line no-restricted-syntax
    error.success ? error.data.error.message : fallbackMessage,
    error.success ? error.data.error.code : undefined,
    error.success ? error.data.error.details : undefined,
  );
};

const responseError = async (response: Response) => {
  const body =
    typeof response.json === 'function'
      ? await response.json().catch(() => undefined)
      : undefined;
  return apiRequestError(response.status, body);
};

/** Request options sending `body`, when given, as JSON. */
export const jsonRequest = (method: string, body?: unknown): RequestInit => ({
  method,
  headers: { 'Content-Type': 'application/json' },
  ...(body === undefined ? {} : { body: JSON.stringify(body) }),
});

/** The body as `schema` describes it, or an error naming what differs. */
const parseResponse = <T>(schema: z.ZodType<T>, body: unknown): T => {
  const result = schema.safeParse(body);
  if (!result.success)
    throw new Error(
      i18n.t('errors.invalidApiResponse', {
        details: z.prettifyError(result.error),
      }),
    );
  return result.data;
};

/** What a request answers, or `null` when the resource does not exist. */
export const nullWhenNotFound = async <T>(
  pending: Promise<T>,
): Promise<T | null> => {
  try {
    return await pending;
  } catch (error) {
    if (
      error instanceof ApiRequestError &&
      error.status === httpStatus.notFound
    )
      return null;
    throw error;
  }
};

export const request = async <T>(
  path: string,
  schema: z.ZodType<T>,
  init?: RequestInit,
): Promise<T> => {
  const response = await responseFor(path, init);
  return parseResponse(
    schema,
    response.status === httpStatus.noContent
      ? undefined
      : await response.json(),
  );
};

/** Offset of the next page of a list returned as a bare array. */
const nextOffsetHeader = 'x-next-offset';

/**
 * One page of a list returned as a bare JSON array, with the offset of the
 * next page when there are more items.
 */
export const requestOffsetPage = async <T>(
  path: string,
  schema: z.ZodType<T[]>,
  init?: RequestInit,
): Promise<{ items: T[]; nextOffset?: number }> => {
  const response = await responseFor(path, init);
  const items = parseResponse(schema, await response.json());
  // `Number('')` is 0, which would load the first page again.
  const next = response.headers.get(nextOffsetHeader)?.trim();
  return {
    items,
    nextOffset: next && /^\d+$/.test(next) ? Number(next) : undefined,
  };
};

const responseFor = async (path: string, init?: RequestInit) => {
  const response = await (init === undefined
    ? apiFetch(path)
    : apiFetch(path, init));
  if (!response.ok) throw await responseError(response);
  return response;
};

export const requestUpload = async <T>(
  path: string,
  data: FormData,
  schema: z.ZodType<T>,
  onProgress?: (progress: number) => void,
  method: 'POST' | 'PUT' = 'POST',
): Promise<T> => {
  if (typeof XMLHttpRequest === 'undefined') {
    const result = await request(path, schema, { method, body: data });
    onProgress?.(100);
    return result;
  }
  return new Promise<T>((resolve, reject) => {
    const upload = new XMLHttpRequest();
    upload.open(method, path);
    upload.withCredentials = true;
    const csrf = csrfToken();
    if (csrf) upload.setRequestHeader(csrfHeader, csrf);
    upload.upload.onprogress = (event) => {
      if (event.lengthComputable)
        onProgress?.(Math.round((event.loaded / event.total) * 100));
    };
    upload.onerror = () =>
      reject(apiRequestError(0, undefined, i18n.t('errors.uploadFailed')));
    upload.onload = () => {
      let body: unknown;
      try {
        body = JSON.parse(upload.responseText);
      } catch {
        body = undefined;
      }
      if (!isSuccessStatus(upload.status)) {
        reject(apiRequestError(upload.status, body));
        return;
      }
      let result: T;
      try {
        result = parseResponse(schema, body);
      } catch (error) {
        reject(error);
        return;
      }
      onProgress?.(100);
      resolve(result);
    };
    upload.send(data);
  });
};

export const requestText = async (path: string, init?: RequestInit) =>
  (await responseFor(path, init)).text();

/** A file the API answers with, byte for byte, such as a CSV export. */
export const requestBlob = async (path: string, init?: RequestInit) =>
  (await responseFor(path, init)).blob();

export const requestNoContent = async (path: string, init?: RequestInit) => {
  await responseFor(path, init);
};

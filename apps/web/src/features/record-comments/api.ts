import { request, requestNoContent, jsonRequest } from '../../api/request';
import {
  commentCountSchema,
  commentInputSchema,
  commentPageSchema,
  createdCommentSchema,
} from './schemas';
import { cursorQuery } from '../../api/listResponse';
import { uuidSegment } from '../../api/pathSegments';

const commentsPath = (recordId: string) =>
  `/api/records/${uuidSegment(recordId)}/comments`;

export const listComments = (recordId: string, cursor?: string) =>
  request(`${commentsPath(recordId)}${cursorQuery(cursor)}`, commentPageSchema);

export const getCommentCount = (recordId: string, signal?: AbortSignal) =>
  request(`${commentsPath(recordId)}/count`, commentCountSchema, { signal });

export const createComment = (recordId: string, body: string) =>
  request(
    commentsPath(recordId),
    createdCommentSchema,
    jsonRequest('POST', commentInputSchema.parse({ body })),
  );

export const updateComment = (
  recordId: string,
  commentId: string,
  revision: number,
  body: string,
) =>
  requestNoContent(
    `${commentsPath(recordId)}/${uuidSegment(commentId)}`,
    jsonRequest('PATCH', { ...commentInputSchema.parse({ body }), revision }),
  );

export const deleteComment = (
  recordId: string,
  commentId: string,
  revision: number,
) =>
  requestNoContent(
    `${commentsPath(recordId)}/${uuidSegment(commentId)}?${new URLSearchParams({ revision: String(revision) })}`,
    { method: 'DELETE' },
  );

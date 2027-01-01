import { searchRecordsRequest, type RecordSearchScope } from '../records/api';
import type { ActionContext } from './actions';

/**
 * What a run works on: the records an action was chosen for or, with
 * `search`, everything that search finds, which names no records itself.
 */
export const runSelection = (
  context: ActionContext,
  search?: RecordSearchScope,
) => ({
  blueprint_id: context.blueprint_id,
  blueprint_version: context.blueprint_version,
  context_id: context.context_id,
  record_ids: search ? [] : context.record_ids,
  ...(search && { search: searchRecordsRequest(search) }),
});

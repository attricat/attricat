import {
  infiniteQueryOptions,
  queryOptions,
  skipToken,
} from '@tanstack/react-query';
import {
  getBlueprintByCode,
  getCurrentBlueprint,
  getDefaultValues,
  getIncomingRelationshipBlueprints,
  getRecordHierarchy,
  getRecordApprovals,
  getRecordForm,
  getRecordLabels,
  getRecordPublicationReadiness,
  getRecordPublications,
  getRecordRetentionHolds,
  getResolvedRecordPreview,
  getStatusTransitions,
  listRecordBlueprints,
  type DefaultValuesRequest,
} from './api';
import { recordQueryKeys } from './queryKeys';
import { listUnresolvedRecordFindings, type Finding } from '../rules/api';
import {
  createdAtCursor,
  nextKeysetCursor,
  type KeysetCursor,
} from '../../api/keysetCursor';

// Revisited virtual rows reuse their result; mutations explicitly invalidate it.
const publicationStaleTimeMs = 60_000;

// Record data loaded ahead, such as a preview whose link is pointed at or a
// side panel's data started with the record, is not fetched again when the
// component showing it mounts; edits invalidate it.
export const readAheadStaleTimeMs = 10_000;

// Which blueprints link to another changes only when one is published, so
// the Explorer filters don't ask again on every mount or window focus.
const incomingRelationshipsStaleTimeMs = 5 * 60_000;

/**
 * A record's display labels by context, built from its blueprint's
 * `dropdown_option` view.
 */
export const recordLabelOptions = (recordId: string) =>
  queryOptions({
    queryKey: recordQueryKeys.labels([recordId]),
    queryFn: ({ signal }) => getRecordLabels([recordId], signal),
  });

/**
 * What a record form's relationship would bring once it links to a target:
 * the values `default_from` copies and the values of suffix paths through it.
 */
export const defaultValuesOptions = (input: DefaultValuesRequest) =>
  queryOptions({
    queryKey: recordQueryKeys.defaultValues(input),
    queryFn: ({ signal }) => getDefaultValues(input, signal),
  });

/** A record's values as seen from a context. */
export const resolvedRecordPreviewOptions = (
  recordId: string,
  /** The context the values are seen from; waits while it is unknown. */
  contextId: string | null,
) =>
  queryOptions({
    queryKey: recordQueryKeys.resolvedPreview(recordId, contextId ?? undefined),
    queryFn: contextId
      ? () => getResolvedRecordPreview(recordId, contextId)
      : skipToken,
    staleTime: readAheadStaleTimeMs,
  });

/**
 * The record's values and blueprint as an editor needs them. The form carries
 * the revision its values belong to, which previews then read from the cache
 * instead of loading it after the record.
 */
export const recordFormOptions = (recordId: string) =>
  queryOptions({
    queryKey: recordQueryKeys.form(recordId),
    queryFn: async ({ client, signal }) => {
      const form = await getRecordForm(recordId, signal);
      const { id, version } = form.blueprint.blueprint;
      client.setQueryData(
        recordQueryKeys.blueprintRevision(id, version),
        (cached) => cached ?? form.blueprint,
      );
      return form;
    },
  });

export const recordPublicationOptions = (recordId: string) =>
  queryOptions({
    queryKey: recordQueryKeys.publication(recordId),
    queryFn: ({ signal }) => getRecordPublications(recordId, signal),
    staleTime: publicationStaleTimeMs,
  });

/**
 * Readiness is evaluated live, so it is refetched whenever it is observed.
 * Waits while the record is unknown.
 */
export const recordPublicationReadinessOptions = (
  recordId: string | undefined,
) =>
  queryOptions({
    queryKey: recordQueryKeys.publicationReadiness(recordId ?? ''),
    queryFn: recordId
      ? ({ signal }) => getRecordPublicationReadiness(recordId, signal)
      : skipToken,
  });

export const recordApprovalsOptions = (recordId: string) =>
  infiniteQueryOptions({
    queryKey: recordQueryKeys.approvals(recordId),
    queryFn: ({ pageParam, signal }) =>
      getRecordApprovals(recordId, pageParam, signal),
    initialPageParam: undefined as KeysetCursor | undefined,
    getNextPageParam: (page) =>
      nextKeysetCursor(page, (approval) => ({
        before_time: approval.approved_at,
        before_id: approval.id,
      })),
    staleTime: readAheadStaleTimeMs,
  });

export const recordRetentionHoldsOptions = (recordId: string) =>
  infiniteQueryOptions({
    queryKey: recordQueryKeys.retentionHolds(recordId),
    queryFn: ({ pageParam, signal }) =>
      getRecordRetentionHolds(recordId, pageParam, signal),
    initialPageParam: undefined as KeysetCursor | undefined,
    getNextPageParam: (page) => nextKeysetCursor(page, createdAtCursor),
    staleTime: readAheadStaleTimeMs,
  });

/** The caller's access to declared status edges from the saved status. */
export const recordStatusTransitionsOptions = (
  recordId: string,
  contextId: string | null,
) =>
  queryOptions({
    queryKey: recordQueryKeys.statusTransitions(recordId, contextId),
    queryFn: ({ signal }) => getStatusTransitions(recordId, contextId, signal),
  });

/** A blueprint with its attributes by code, at its current version unless one is given. */
export const blueprintByCodeOptions = (code: string, version?: number) =>
  queryOptions({
    queryKey: recordQueryKeys.blueprintByCode(code, version),
    queryFn: ({ signal }) => getBlueprintByCode(code, version, signal),
  });

/** The blueprints a search of `code` can reach back through. */
export const incomingRelationshipBlueprintsOptions = (code: string) =>
  queryOptions({
    queryKey: recordQueryKeys.incomingRelationshipBlueprints(code),
    queryFn: ({ signal }) => getIncomingRelationshipBlueprints(code, signal),
    staleTime: incomingRelationshipsStaleTimeMs,
  });

/**
 * Every record blueprint, archived ones included; pass choices through
 * `offeredBlueprints` to leave those out.
 */
export const recordBlueprintsOptions = () =>
  queryOptions({
    queryKey: recordQueryKeys.blueprints(),
    queryFn: ({ signal }) => listRecordBlueprints(signal),
  });

/** A blueprint at its current version, once its id is known. */
export const currentBlueprintOptions = (blueprintId: string | undefined) =>
  queryOptions({
    queryKey: recordQueryKeys.currentBlueprint(blueprintId ?? ''),
    queryFn: blueprintId ? () => getCurrentBlueprint(blueprintId) : skipToken,
  });

/** A record's ancestors along `field`, as seen from a context once known. */
export const recordHierarchyOptions = (
  recordId: string,
  contextId: string | null | undefined,
  field: string,
) =>
  queryOptions({
    queryKey: recordQueryKeys.hierarchy(recordId, contextId ?? '', field),
    queryFn: contextId
      ? () => getRecordHierarchy(recordId, contextId, field)
      : skipToken,
  });

/**
 * Every unresolved finding of a record, following the API's pages to the
 * end, so field diagnostics do not miss findings past the first page.
 */
export const recordDiagnosticFindingsOptions = (recordId: string) =>
  queryOptions({
    queryKey: recordQueryKeys.diagnosticFindings(recordId),
    queryFn: async () => {
      const findings: Finding[] = [];
      let offset: number | undefined = 0;
      while (offset !== undefined) {
        const page = await listUnresolvedRecordFindings(recordId, offset);
        findings.push(...page.items);
        // An offset that does not move on would load the same page forever.
        offset =
          page.nextOffset !== undefined && page.nextOffset > offset
            ? page.nextOffset
            : undefined;
      }
      return findings;
    },
    staleTime: readAheadStaleTimeMs,
  });

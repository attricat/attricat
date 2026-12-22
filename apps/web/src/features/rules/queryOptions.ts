import { infiniteQueryOptions, queryOptions } from '@tanstack/react-query';
import { firstPageCursor, nextPageCursor } from '../../api/listResponse';
import { readAheadStaleTimeMs } from '../records/queryOptions';
import {
  countFindings,
  getRule,
  getRuleRun,
  getUnresolvedRecordFindingCount,
  listRecordRuleRuns,
  listRecordRules,
  listRuleRevisions,
  listRecentRuleRuns,
  listRuleRuns,
  listFindingsPage,
  listRules,
  listUnresolvedRecordFindings,
} from './api';
import { ruleQueryKeys } from './queryKeys';
import type { FindingsSearch, RunsSearch } from './schemas';
import { isActiveRun } from './runCompletion';
import { RULE_RUN_POLL_MS } from './constants';

/** The workspace's rule runs that match `search`, newest first, refreshed
 * while one has not finished. */
export const ruleRunsOptions = (search: RunsSearch = {}) =>
  infiniteQueryOptions({
    queryKey: ruleQueryKeys.runsPage(search),
    queryFn: ({ pageParam }) => listRuleRuns(search, pageParam),
    initialPageParam: firstPageCursor,
    getNextPageParam: nextPageCursor,
    refetchInterval: (query) =>
      query.state.data?.pages.some((page) => page.items.some(isActiveRun))
        ? RULE_RUN_POLL_MS
        : false,
  });

/** A rule's most recent runs, refreshed while one has not finished. */
export const recentRuleRunsOptions = (ruleId: string) =>
  queryOptions({
    queryKey: ruleQueryKeys.ruleRuns(ruleId),
    queryFn: () => listRecentRuleRuns(ruleId),
    refetchInterval: (query) =>
      query.state.data?.some(isActiveRun) ? RULE_RUN_POLL_MS : false,
  });

/** One run, polled until it finishes or can no longer be read. */
export const ruleRunOptions = (runId: string) =>
  queryOptions({
    queryKey: ruleQueryKeys.run(runId),
    queryFn: () => getRuleRun(runId),
    refetchInterval: (query) =>
      query.state.status !== 'error' &&
      (!query.state.data || isActiveRun(query.state.data))
        ? RULE_RUN_POLL_MS
        : false,
  });

export const ruleDefinitionsOptions = () =>
  queryOptions({
    queryKey: ruleQueryKeys.definitions(),
    queryFn: listRules,
  });

/** The rules of a record's blueprint, readable by the record's readers. */
export const recordRulesOptions = (recordId: string) =>
  queryOptions({
    queryKey: ruleQueryKeys.recordRules(recordId),
    queryFn: () => listRecordRules(recordId),
    staleTime: readAheadStaleTimeMs,
  });

export const ruleOptions = (ruleId: string) =>
  queryOptions({
    queryKey: ruleQueryKeys.rule(ruleId),
    queryFn: () => getRule(ruleId),
  });

/** The findings page's findings that match `search`, page by page. */
export const findingsPageOptions = (search: FindingsSearch) =>
  infiniteQueryOptions({
    queryKey: ruleQueryKeys.findingsPage(search),
    queryFn: ({ pageParam }) => listFindingsPage(search, pageParam),
    initialPageParam: firstPageCursor,
    getNextPageParam: nextPageCursor,
  });

/** How many findings match `search`; refreshed with every finding list. */
export const findingsCountOptions = (search: FindingsSearch) =>
  queryOptions({
    queryKey: ruleQueryKeys.findingsCount(search),
    queryFn: () => countFindings(search),
  });

/** A rule's saved revisions, newest first. */
export const ruleRevisionsOptions = (ruleId: string) =>
  queryOptions({
    queryKey: ruleQueryKeys.revisions(ruleId),
    queryFn: () => listRuleRevisions(ruleId),
  });

/**
 * A record's unresolved findings, page by page. The findings panel refreshes
 * them when checks finish.
 */
export const recordFindingsOptions = (recordId: string) =>
  infiniteQueryOptions({
    queryKey: ruleQueryKeys.findings(recordId),
    queryFn: ({ pageParam }) =>
      listUnresolvedRecordFindings(recordId, pageParam),
    initialPageParam: firstPageCursor,
    getNextPageParam: nextPageCursor,
    staleTime: readAheadStaleTimeMs,
  });

/** How many unresolved findings a record has; refreshed with its findings. */
export const recordFindingCountOptions = (recordId: string) =>
  queryOptions({
    queryKey: ruleQueryKeys.findingCount(recordId),
    queryFn: () => getUnresolvedRecordFindingCount(recordId),
    select: (data) => data.count,
    staleTime: readAheadStaleTimeMs,
  });

/** A record's rule runs; the findings panel polls them while checks run. */
export const recordRuleRunsOptions = (recordId: string) =>
  queryOptions({
    queryKey: ruleQueryKeys.recordRuns(recordId),
    queryFn: () => listRecordRuleRuns(recordId),
    staleTime: readAheadStaleTimeMs,
  });

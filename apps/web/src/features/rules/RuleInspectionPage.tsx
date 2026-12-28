import { useAcknowledgeFinding } from './useAcknowledgeFinding';
import { useAcknowledgeFindings } from './useAcknowledgeFindings';
import { useInfiniteQuery, useQuery } from '@tanstack/react-query';
import { NextPageButton } from '../../components/LoadMoreButton';
import { useNavigate } from '@tanstack/react-router';
import { Box, Tabs } from '@mui/material';
import { PlusIcon } from 'lucide-react';
import { useMemo } from 'react';
import { useTranslation } from 'react-i18next';
import { ApiErrorAlert } from '../../components/ApiErrorAlert';
import { PageContainer } from '../../components/PageContainer';
import { PageHeader } from '../../components/PageHeader';
import { RouterButton, RouterTab } from '../../components/RouterLink';
import { DryRunDialog } from './DryRunDialog';
import { useRunRule } from './useRunRule';
import { useCan } from '../auth/useCan';
import type { FindingsSearch, RunsSearch } from './api';
import {
  RULE_SECTION_FINDINGS,
  RULE_SECTION_RULES,
  RULE_SECTION_RUNS,
  RULE_SECTIONS,
  findingStates,
  ruleRoutes,
  type RuleInspectionSection,
} from './constants';
import { FindingsSection } from './FindingsSection';
import {
  findingsCountOptions,
  findingsPageOptions,
  ruleDefinitionsOptions,
  ruleRunsOptions,
} from './queryOptions';
import { useRefreshFindingsAfterRuns } from './runCompletion';
import { rulesById } from './rulesById';
import { useRecordLabels } from '../records/useRecordLabels';
import { RulesSection } from './RulesSection';
import { RuleToggleError } from './RuleToggleError';
import { useToggleRule } from './useToggleRule';
import { RunsSection } from './RunsSection';
import {
  RuleFindingIcon,
  RuleIcon,
  RuleRunIcon,
} from '../../components/systemIcons';
import { compactIconSize } from '../../components/iconSizes';
import { useTabAccessibility } from '../../components/useTabAccessibility';
import type { LucideIcon } from 'lucide-react';
import { capabilities } from '../auth/capabilities';
import { blueprintCatalogueOptions } from '../blueprints/queryOptions';
import { contextListOptions } from '../contexts/queryOptions';

const sectionIcons = {
  [RULE_SECTION_RULES]: RuleIcon,
  [RULE_SECTION_FINDINGS]: RuleFindingIcon,
  [RULE_SECTION_RUNS]: RuleRunIcon,
} satisfies Record<RuleInspectionSection, LucideIcon>;

const noFindingsSearch: FindingsSearch = {};
const noRunsSearch: RunsSearch = {};

export const RuleInspectionPage = ({
  section,
  findingsSearch = noFindingsSearch,
  runsSearch = noRunsSearch,
}: {
  section: RuleInspectionSection;
  /** The findings section's filters, from its URL. */
  findingsSearch?: FindingsSearch;
  /** The run history's filters, from its URL. */
  runsSearch?: RunsSearch;
}) => {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const canManage = useCan(capabilities.rulesManage);
  // Findings and runs name their rule from the definitions.
  const rules = useQuery(ruleDefinitionsOptions());
  const rulesByIdMap = rulesById(rules.data ?? []);
  const findingsShown = section === RULE_SECTION_FINDINGS;
  const findings = useInfiniteQuery({
    ...findingsPageOptions(findingsSearch),
    enabled: findingsShown,
  });
  const findingItems = findings.data?.pages.flatMap((page) => page.items);
  // Rules name their blueprint, and the findings filters offer the
  // workspace's blueprints and contexts.
  const blueprints = useQuery({
    ...blueprintCatalogueOptions(),
    enabled: findingsShown || section === RULE_SECTION_RULES,
  });
  const contexts = useQuery({
    ...contextListOptions(),
    enabled: findingsShown,
  });
  const runs = useInfiniteQuery({
    ...ruleRunsOptions(runsSearch),
    enabled: section === RULE_SECTION_RUNS,
  });
  const loadedRuns = useMemo(
    () => runs.data?.pages.flatMap((page) => page.items),
    [runs.data],
  );
  useRefreshFindingsAfterRuns(loadedRuns, runs.isSuccess);
  // Name the records the visible findings and runs refer to.
  const recordLabels = useRecordLabels(
    findingsShown
      ? (findingItems ?? []).map((finding) => finding.record_id)
      : section === RULE_SECTION_RUNS
        ? (loadedRuns ?? []).flatMap((run) =>
            run.scope_record_id ? [run.scope_record_id] : [],
          )
        : [],
  );
  const acknowledge = useAcknowledgeFinding();
  const acknowledgeMany = useAcknowledgeFindings();
  /** Resolves to whether the findings were acknowledged. */
  const acknowledgeBulk = (
    selection: Parameters<typeof acknowledgeMany.mutateAsync>[0],
  ) =>
    acknowledgeMany.mutateAsync(selection).then(
      () => true,
      () => false,
    );
  const findingsTotal = useQuery({
    ...findingsCountOptions(findingsSearch),
    enabled: findingsShown,
  });
  const openSearch = { ...findingsSearch, state: findingStates.open };
  // Acknowledging every match is only offered while open findings are listed.
  const listsOpen =
    findingsSearch.state !== findingStates.acknowledged &&
    findingsSearch.state !== findingStates.resolved;
  const openMatching = useQuery({
    ...findingsCountOptions(openSearch),
    enabled: findingsShown && canManage && listsOpen,
  });
  const { run, dryRun, closeDryRun } = useRunRule();
  const toggle = useToggleRule();

  const tabId = useTabAccessibility();
  const activeSectionIndex = RULE_SECTIONS.findIndex(
    (item) => item.key === section,
  );

  return (
    <PageContainer>
      <PageHeader
        icon={RuleIcon}
        title={t('rules.title')}
        description={t('rules.description')}
        actions={
          canManage && (
            <RouterButton
              startIcon={<PlusIcon />}
              to={ruleRoutes.create}
              variant="contained"
            >
              {t('rules.newRule')}
            </RouterButton>
          )
        }
      />
      <Tabs
        aria-label={t('rules.inspectionTabs')}
        sx={{ mt: 3 }}
        value={activeSectionIndex}
      >
        {RULE_SECTIONS.map((item, index) => {
          const Icon = sectionIcons[item.key];
          return (
            <RouterTab
              {...tabId.tab(index)}
              icon={<Icon aria-hidden size={compactIconSize} />}
              key={item.to}
              label={t(`rules.sections.${item.key}`)}
              to={item.to}
              value={index}
            />
          );
        })}
      </Tabs>
      <Box {...tabId.panel(activeSectionIndex)}>
        {section === RULE_SECTION_RULES && run.error && (
          <ApiErrorAlert error={run.error} sx={{ mt: 3 }} />
        )}
        {section === RULE_SECTION_RULES && (
          <RuleToggleError sx={{ mt: 3 }} toggle={toggle} />
        )}
        {section === RULE_SECTION_FINDINGS && acknowledge.error && (
          <ApiErrorAlert error={acknowledge.error} sx={{ mt: 3 }} />
        )}
        {section === RULE_SECTION_RULES && (
          <RulesSection
            blueprints={blueprints.data ?? []}
            canManage={canManage}
            error={rules.error}
            onRetry={() => void rules.refetch()}
            onRun={(rule, dryRun) => {
              toggle.reset();
              run.mutate({ rule, dryRun });
            }}
            onToggle={(rule, enabled) => {
              run.reset();
              toggle.mutate({ rule, enabled });
            }}
            running={run.isPending || toggle.isPending}
            rules={rules.data}
          />
        )}
        {section === RULE_SECTION_FINDINGS && (
          <FindingsSection
            onAcknowledge={(id) => acknowledge.mutate(id)}
            acknowledging={acknowledge.isPending}
            canManage={canManage}
            error={findings.isFetchNextPageError ? null : findings.error}
            onRetry={() => void findings.refetch()}
            recordLabels={recordLabels}
            findings={findingItems}
            filters={findingsSearch}
            onFiltersChange={(search) =>
              void navigate({ to: ruleRoutes.findings, search })
            }
            rules={rules.data ?? []}
            blueprints={blueprints.data ?? []}
            contexts={contexts.data ?? []}
            hasNextPage={findings.hasNextPage}
            isFetchingNextPage={findings.isFetchingNextPage}
            nextPageError={
              findings.isFetchNextPageError ? findings.error : null
            }
            onLoadMore={() => void findings.fetchNextPage()}
            rulesById={rulesByIdMap}
            total={findingsTotal.data?.count}
            openMatching={listsOpen ? openMatching.data?.count : undefined}
            bulk={{
              acknowledgeSelected: (ids) =>
                acknowledgeBulk({ findingIds: ids }),
              acknowledgeMatching: () =>
                acknowledgeBulk({ matching: findingsSearch }),
              isPending: acknowledgeMany.isPending,
              error: acknowledgeMany.error,
              reset: acknowledgeMany.reset,
            }}
          />
        )}
        {section === RULE_SECTION_RUNS && (
          <>
            <RunsSection
              recordLabels={recordLabels}
              error={runs.error}
              onRetry={() => void runs.refetch()}
              rulesById={rulesByIdMap}
              runs={loadedRuns}
              filters={{
                rules: rules.data ?? [],
                search: runsSearch,
                onChange: (search) =>
                  void navigate({ to: ruleRoutes.runs, search }),
              }}
            />
            <NextPageButton query={runs} sx={{ mt: 2 }} />
          </>
        )}
      </Box>
      <DryRunDialog dryRun={dryRun} onClose={closeDryRun} />
    </PageContainer>
  );
};

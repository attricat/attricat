import { useQuery } from '@tanstack/react-query';
import { Suspense } from 'react';
import { Navigate } from '@tanstack/react-router';
import { Box, Tabs } from '@mui/material';
import type { LucideIcon } from 'lucide-react';
import { compactIconSize } from '../../components/iconSizes';
import { PageContainer } from '../../components/PageContainer';
import { PageHeader } from '../../components/PageHeader';
import {
  AgentIcon,
  ExportIcon,
  InvitationIcon,
  MemberIcon,
  RoleIcon,
  SidebarNavigationIcon,
  SingleSignOnIcon,
  TagColorIcon,
  TeamIcon,
  UsageIcon,
  WorkspaceIcon,
} from '../../components/systemIcons';
import { useTabAccessibility } from '../../components/useTabAccessibility';
import { useTranslation } from 'react-i18next';
import { WorkspaceAgentSection } from './WorkspaceAgentSection';
import { WorkspaceExportSection } from './WorkspaceExportSection';
import { WorkspaceInvitationsSection } from './WorkspaceInvitationsSection';
import { WorkspaceMembersSection } from './WorkspaceMembersSection';
import { WorkspaceRolesSection } from './WorkspaceRolesSection';
import { WorkspaceSignInSection } from './WorkspaceSignInSection';
import { WorkspaceTagColorsSection } from './WorkspaceTagColorsSection';
import { WorkspaceTeamsSection } from './WorkspaceTeamsSection';
import { WorkspaceUsageSection } from '../usage/WorkspaceUsageSection';
import { sessionOptions } from '../auth/queryOptions';
import { ApiErrorAlert } from '../../components/ApiErrorAlert';
import { RouterTab } from '../../components/RouterLink';
import { capabilities as capabilityCodes } from '../auth/capabilities';
import type { Capability } from '../auth/useCan';
import { lazyComponent } from '../../components/lazyComponent';
import { LoadingState } from '../../components/LoadingState';

// Reordering shortcuts brings dnd-kit, which no other section needs.
const WorkspaceNavigationSection = lazyComponent(
  () => import('./WorkspaceNavigationSection'),
  'WorkspaceNavigationSection',
);

const workspaceSections = {
  members: 'members',
  teams: 'teams',
  roles: 'roles',
  invitations: 'invitations',
  navigation: 'navigation',
  tagColors: 'tag-colors',
  agent: 'agent',
  signIn: 'sign-in',
  usage: 'usage',
  export: 'export',
} as const;

type WorkspaceManagementSection =
  (typeof workspaceSections)[keyof typeof workspaceSections];

const sections = [
  {
    labelKey: 'workspace.members',
    section: workspaceSections.members,
    icon: MemberIcon,
    to: '/manage/workspace/members',
    capability: capabilityCodes.membersManage,
  },
  {
    labelKey: 'workspace.teams',
    section: workspaceSections.teams,
    icon: TeamIcon,
    to: '/manage/workspace/teams',
    capability: capabilityCodes.membersManage,
  },
  {
    labelKey: 'workspace.roles',
    section: workspaceSections.roles,
    icon: RoleIcon,
    to: '/manage/workspace/roles',
    capability: capabilityCodes.rolesManage,
  },
  {
    labelKey: 'workspace.invitations',
    section: workspaceSections.invitations,
    icon: InvitationIcon,
    to: '/manage/workspace/invitations',
    capability: capabilityCodes.membersManage,
  },
  {
    labelKey: 'workspace.navigation',
    section: workspaceSections.navigation,
    icon: SidebarNavigationIcon,
    to: '/manage/workspace/navigation',
    capability: capabilityCodes.workspaceNavigationManage,
  },
  {
    labelKey: 'workspace.tagColors',
    section: workspaceSections.tagColors,
    icon: TagColorIcon,
    to: '/manage/workspace/tag-colors',
    capability: capabilityCodes.tagColorsManage,
  },
  {
    labelKey: 'workspace.agent',
    section: workspaceSections.agent,
    icon: AgentIcon,
    to: '/manage/workspace/agent',
    capability: capabilityCodes.agentsManage,
  },
  {
    labelKey: 'workspace.signIn',
    section: workspaceSections.signIn,
    icon: SingleSignOnIcon,
    to: '/manage/workspace/sign-in',
    capability: capabilityCodes.workspaceManage,
  },
  {
    labelKey: 'workspace.usage',
    section: workspaceSections.usage,
    icon: UsageIcon,
    to: '/manage/workspace/usage',
    capability: capabilityCodes.usageRead,
  },
  {
    labelKey: 'workspace.export',
    section: workspaceSections.export,
    icon: ExportIcon,
    to: '/manage/workspace/export',
    capability: capabilityCodes.workspaceManage,
  },
] as const satisfies readonly {
  labelKey: string;
  section: WorkspaceManagementSection;
  icon: LucideIcon;
  to: string;
  capability: Capability;
}[];

export const WorkspaceManagementPage = ({
  section: requestedSection,
}: {
  /** The section to show; the first one the caller may manage when absent. */
  section?: WorkspaceManagementSection;
}) => {
  const { t } = useTranslation();
  const tabId = useTabAccessibility();
  const session = useQuery(sessionOptions());
  const capabilities = session.data?.capabilities;
  const can = (capability: Capability) => capabilities?.[capability] === true;
  const allowedSections = sections.filter((item) => can(item.capability));
  const fallback = allowedSections[0] ?? sections[0];
  if (!requestedSection && session.data)
    return <Navigate replace to={fallback.to} />;
  const section = requestedSection ?? fallback.section;
  // Before the session loads no section is allowed, so no tab is selected.
  const activeTab = allowedSections.findIndex(
    (item) => item.section === section,
  );

  return (
    <PageContainer>
      <PageHeader
        description={t('workspace.active', {
          workspace: session.data?.login_identifier ?? t('workspace.loading'),
        })}
        icon={WorkspaceIcon}
        title={t('workspace.title')}
      />
      {/* Each section starts with its own top margin. */}
      {allowedSections.length > 0 && (
        <Tabs
          aria-label={t('workspace.title')}
          allowScrollButtonsMobile
          scrollButtons="auto"
          value={activeTab === -1 ? false : activeTab}
          variant="scrollable"
        >
          {allowedSections.map((item, index) => (
            <RouterTab
              {...tabId.tab(index)}
              icon={<item.icon aria-hidden size={compactIconSize} />}
              key={item.section}
              label={t(item.labelKey)}
              to={item.to}
              value={index}
            />
          ))}
        </Tabs>
      )}
      <ApiErrorAlert error={session.error} />
      {/* Capabilities are unknown until the session loads, so sections would
          otherwise flash their refusal. */}
      {!session.isPending && (
        <Box {...tabId.panel(Math.max(activeTab, 0))}>
          {section === workspaceSections.members && (
            <WorkspaceMembersSection
              canManage={can(capabilityCodes.membersManage)}
              canGrantRoles={can(capabilityCodes.rolesGrant)}
              currentUserId={session.data?.user_id}
              workspaceId={session.data?.workspace_id}
            />
          )}
          {section === workspaceSections.teams && (
            <WorkspaceTeamsSection
              canManage={can(capabilityCodes.membersManage)}
            />
          )}
          {section === workspaceSections.roles && (
            <WorkspaceRolesSection
              canManage={can(capabilityCodes.rolesManage)}
            />
          )}
          {section === workspaceSections.navigation && (
            <Suspense
              fallback={
                <LoadingState sx={{ mt: 3 }}>
                  {t('common.loading')}
                </LoadingState>
              }
            >
              <WorkspaceNavigationSection
                canManage={can(capabilityCodes.workspaceNavigationManage)}
              />
            </Suspense>
          )}
          {section === workspaceSections.tagColors && (
            <WorkspaceTagColorsSection
              canManage={can(capabilityCodes.tagColorsManage)}
            />
          )}
          {section === workspaceSections.agent && (
            <WorkspaceAgentSection
              canManage={can(capabilityCodes.agentsManage)}
            />
          )}
          {section === workspaceSections.signIn && (
            <WorkspaceSignInSection
              canManage={can(capabilityCodes.workspaceManage)}
            />
          )}
          {section === workspaceSections.usage && <WorkspaceUsageSection />}
          {section === workspaceSections.export && (
            <WorkspaceExportSection
              canManage={can(capabilityCodes.workspaceManage)}
            />
          )}
          {section === workspaceSections.invitations && (
            <WorkspaceInvitationsSection
              canManage={can(capabilityCodes.membersManage)}
              workspaceId={session.data?.workspace_id}
            />
          )}
        </Box>
      )}
    </PageContainer>
  );
};

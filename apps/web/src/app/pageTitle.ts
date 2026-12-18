import type { TFunction } from 'i18next';
import { shortId } from '../components/shortId';

const titleSeparator = ' · ';
/** The URL segment of a page that creates a resource rather than showing one. */
const newResourceSegment = 'new';
/** The URL segment of a page that starts a new revision of a resource. */
const revisionsSegment = 'revisions';

/** A page title from its parts, the most specific first. */
export const joinTitle = (...parts: string[]) => parts.join(titleSeparator);

type Segments = (string | undefined)[];

const agentsTitle = (t: TFunction, [conversation]: Segments) => {
  if (conversation === newResourceSegment)
    return t('agents.newAgentConversation');
  return conversation
    ? joinTitle(t('agents.conversation'), shortId(conversation))
    : t('agents.agentConversations');
};

const recordsTitle = (t: TFunction, [recordId, subpage]: Segments) => {
  if (recordId === newResourceSegment) return t('records.createRecord');
  const record = `${t('workspace.record')} ${recordId ? shortId(recordId) : ''}`;
  const subpageKeys: Record<string, string> = {
    changes: 'records.changes',
    migrate: 'records.upgradeRecord',
  };
  const subpageKey = subpage ? subpageKeys[subpage] : undefined;
  return subpageKey ? joinTitle(t(subpageKey), record) : record;
};

const blueprintsTitle = (t: TFunction, [blueprintId, subpage]: Segments) => {
  if (blueprintId === newResourceSegment) return t('blueprints.newBlueprint');
  if (!blueprintId) return t('navigation.blueprints');
  return subpage === revisionsSegment
    ? t('blueprints.newBlueprintRevision')
    : joinTitle(t('navigation.blueprints'), shortId(blueprintId));
};

const workflowsTitle = (t: TFunction, [workflowId, subpage]: Segments) => {
  if (workflowId === newResourceSegment) return t('workflows.newWorkflow');
  if (!workflowId) return t('navigation.workflows');
  return subpage === revisionsSegment
    ? t('workflows.newRevision')
    : joinTitle(t('navigation.workflows'), shortId(workflowId));
};

const extensionManagementPageKeys: Record<string, string> = {
  installed: 'extensions.installed',
  layout: 'extensions.layout',
  marketplace: 'extensions.marketplace',
  sideload: 'extensions.uploadTitle',
};

/** Solutions pages; one pack's name is known only once it loads. */
const solutionsTitle = (t: TFunction, [page, id]: Segments) => {
  const solutions = t('navigation.solutions');
  if (!page) return solutions;
  if (page === 'installs' || page === 'installed')
    return joinTitle(solutions, shortId(id ?? ''));
  return joinTitle(solutions, page);
};

const extensionsManagementTitle = (t: TFunction, [page]: Segments) => {
  if (!page) return t('navigation.extensions');
  const key = extensionManagementPageKeys[page];
  return key ? t(key) : joinTitle(t('navigation.extensions'), page);
};

const rulesSectionKeys: Record<string, string> = {
  findings: 'app.findings',
  runs: 'app.runs',
};

const rulesTitle = (t: TFunction, [section]: Segments) => {
  const key = section ? rulesSectionKeys[section] : undefined;
  return key ? joinTitle(t('navigation.rules'), t(key)) : t('navigation.rules');
};

/** Workspace sections whose title key differs from their path segment. */
const workspaceSectionKeys: Record<string, string | undefined> = {
  'tag-colors': 'workspace.tagColors',
  'sign-in': 'workspace.signIn',
};

const simpleManagementPageKeys: Record<string, string> = {
  'audit-log': 'navigation.auditLog',
  'background-processing': 'navigation.backgroundProcessing',
  'data-health': 'navigation.dataHealth',
  exports: 'navigation.exports',
  lexicon: 'navigation.lexicon',
  'system-health': 'navigation.systemHealth',
};

const managementTitle = (t: TFunction, [group, ...rest]: Segments) => {
  const [item] = rest;
  switch (group) {
    case undefined:
      return t('navigation.dashboard');
    case 'blueprints':
      return blueprintsTitle(t, rest);
    case 'workflows':
      return workflowsTitle(t, rest);
    case 'extensions':
      return extensionsManagementTitle(t, rest);
    case 'solutions':
      return solutionsTitle(t, rest);
    case 'workspace':
      return item
        ? joinTitle(
            t(workspaceSectionKeys[item] ?? `workspace.${item}`),
            t('navigation.workspaceManagement'),
          )
        : t('navigation.workspaceManagement');
    case 'rules':
      return rulesTitle(t, rest);
    case 'contexts':
      return item === newResourceSegment
        ? t('contexts.createContext')
        : t('navigation.contexts');
    case 'reusable-attributes':
      return item && item !== newResourceSegment
        ? joinTitle(t('navigation.reusableAttributes'), shortId(item))
        : t('navigation.reusableAttributes');
    default: {
      const key = simpleManagementPageKeys[group];
      return key ? t(key) : t('errors.notFoundTitle');
    }
  }
};

const sectionTitle = (t: TFunction, [section, ...rest]: Segments) => {
  const [group] = rest;
  switch (section) {
    case undefined:
      return t('dashboard.title');
    case 'login':
      return t('auth.signIn');
    case 'password-reset':
      return t('auth.resetPassword');
    case 'oidc':
      return t('auth.signIn');
    case 'onboarding':
      return t('navigation.workspaceManagement');
    case 'invitations':
      return t('workspace.invitations');
    case 'cli-login':
      return t('cliLogin.title');
    case 'profile':
      if (group === 'extension-runs') return t('profile.extensionRuns');
      if (group !== 'personal-access-tokens') return t('navigation.profile');
      return rest[1] === newResourceSegment
        ? t('profile.createToken')
        : t('profile.tokenList');
    case 'agents':
      return agentsTitle(t, rest);
    case 'explore':
      return t('navigation.recordExplorer');
    case 'inbox':
      return t('navigation.inbox');
    case 'records':
      return recordsTitle(t, rest);
    case 'users':
      return t('users.userProfile');
    case 'extensions':
      return rest[1] && group
        ? joinTitle(t('navigation.apps'), group)
        : t('navigation.apps');
    case 'manage':
      return managementTitle(t, rest);
    default:
      return t('errors.notFoundTitle');
  }
};

// Match the most specific routes first. Resource names are filled in by detail pages
// after their data loads; these labels also serve as useful loading/error fallbacks.
export const pageTitle = (pathname: string, t: TFunction): string =>
  joinTitle(
    sectionTitle(t, pathname.split('/').filter(Boolean)),
    t('app.attricat'),
  );

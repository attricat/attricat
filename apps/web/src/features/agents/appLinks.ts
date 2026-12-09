import { navigationRoutes } from '../../components/navigation';
import { blueprintDetailTabNames } from '../blueprints/constants';
import { uuidPattern } from './constants';

/**
 * Pages the agent's get_app_link tool links to that need no ID. Keep in step
 * with `AppPage` in the agent runtime.
 */
const fixedAppPages = new Set<string>([
  navigationRoutes.blueprints,
  navigationRoutes.contexts,
  navigationRoutes.dataHealth,
  navigationRoutes.rules,
  `${navigationRoutes.rules}/findings`,
  `${navigationRoutes.rules}/runs`,
  navigationRoutes.workflows,
  navigationRoutes.extensions,
  `${navigationRoutes.extensions}/failures`,
  navigationRoutes.backgroundProcessing,
  navigationRoutes.auditLog,
  `${navigationRoutes.workspace}/members`,
  `${navigationRoutes.workspace}/agent`,
  navigationRoutes.explore,
  navigationRoutes.inbox,
]);

const escaped = (path: string) => path.replace(/[.*+?^${}()|[\]\\/-]/g, '\\$&');
const blueprintTabs = Object.values(blueprintDetailTabNames).join('|');

const appLinkPatterns = [
  new RegExp(`^/records/${uuidPattern}$`, 'i'),
  new RegExp(
    `^${escaped(navigationRoutes.explore)}\\?savedView=${uuidPattern}$`,
    'i',
  ),
  new RegExp(
    `^${escaped(navigationRoutes.blueprints)}/${uuidPattern}(\\?tab=(${blueprintTabs}))?$`,
    'i',
  ),
  new RegExp(
    `^${escaped(navigationRoutes.blueprints)}/${uuidPattern}/revisions/[1-9][0-9]*$`,
    'i',
  ),
];

/**
 * Whether a URL the agent wrote is a page of this app it may link to. Model
 * text can be steered by data it reads, so only known in-app paths become
 * links; anything else is left as plain text.
 */
export const isAppLink = (url: string) =>
  fixedAppPages.has(url) ||
  appLinkPatterns.some((pattern) => pattern.test(url));

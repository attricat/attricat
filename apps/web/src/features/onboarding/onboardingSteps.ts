import type { DocumentationPage } from '../../app/documentation';
import {
  BlueprintIcon,
  ContextIcon,
  ExtensionIcon,
  SolutionPackIcon,
  WorkspaceIcon,
} from '../../components/systemIcons';
import { capabilities } from '../auth/capabilities';

export type OnboardingCapabilities = {
  blueprints_write?: boolean;
  extensions_read?: boolean;
  members_manage?: boolean;
  solution_packs_manage?: boolean;
};

type OnboardingStep = {
  actionKey: string;
  capability?: keyof OnboardingCapabilities;
  descriptionKey: string;
  documentationPage: DocumentationPage;
  icon: typeof BlueprintIcon;
  titleKey: string;
  to:
    | '/manage/blueprints/new'
    | '/manage/contexts'
    | '/manage/workspace/invitations'
    | '/manage/extensions'
    | '/manage/solutions';
};

const onboardingSteps: readonly OnboardingStep[] = [
  {
    actionKey: 'onboarding.steps.solution.action',
    capability: capabilities.solutionPacksManage,
    descriptionKey: 'onboarding.steps.solution.description',
    documentationPage: 'solutionPacks',
    icon: SolutionPackIcon,
    titleKey: 'onboarding.steps.solution.title',
    to: '/manage/solutions',
  },
  {
    actionKey: 'onboarding.steps.blueprint.action',
    capability: capabilities.blueprintsWrite,
    descriptionKey: 'onboarding.steps.blueprint.description',
    documentationPage: 'blueprints',
    icon: BlueprintIcon,
    titleKey: 'onboarding.steps.blueprint.title',
    to: '/manage/blueprints/new',
  },
  {
    actionKey: 'onboarding.steps.contexts.action',
    descriptionKey: 'onboarding.steps.contexts.description',
    documentationPage: 'contexts',
    icon: ContextIcon,
    titleKey: 'onboarding.steps.contexts.title',
    to: '/manage/contexts',
  },
  {
    actionKey: 'onboarding.steps.invite.action',
    capability: capabilities.membersManage,
    descriptionKey: 'onboarding.steps.invite.description',
    documentationPage: 'workspaces',
    icon: WorkspaceIcon,
    titleKey: 'onboarding.steps.invite.title',
    to: '/manage/workspace/invitations',
  },
  {
    actionKey: 'onboarding.steps.extensions.action',
    capability: capabilities.extensionsRead,
    descriptionKey: 'onboarding.steps.extensions.description',
    documentationPage: 'extensions',
    icon: ExtensionIcon,
    titleKey: 'onboarding.steps.extensions.title',
    to: '/manage/extensions',
  },
];

const canCreateBlueprints = (capabilities?: OnboardingCapabilities) =>
  capabilities?.blueprints_write === true;

export const getVisibleOnboardingSteps = (
  capabilities?: OnboardingCapabilities,
) =>
  canCreateBlueprints(capabilities)
    ? onboardingSteps.filter(
        (step) =>
          step.capability === undefined ||
          capabilities?.[step.capability] === true,
      )
    : [];

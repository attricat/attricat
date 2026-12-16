import { StepsDiagram } from './StepsDiagram';
import { useHintTranslation } from './useHintTranslation';

// Codes in these examples are identifiers, so they are not translated.
const channelCode = 'PL-web';
const titleCode = 'title';
const ruleCode = 'has-title';
const reviewTag = 'needs-review';

/** Editing a published record withdraws its publication. */
export const PublishingDiagram = () => {
  const { t } = useHintTranslation();
  const shirt = t('samples.shirt');
  return (
    <StepsDiagram
      label={t('publishing.diagram')}
      steps={[
        {
          code: channelCode,
          tag: t('publishing.published'),
          title: shirt,
        },
        {
          code: titleCode,
          tag: t('edited'),
          title: t('samples.whiteShirt'),
        },
        {
          code: channelCode,
          tag: t('publishing.withdrawn'),
          title: t('samples.whiteShirt'),
        },
      ]}
    />
  );
};

/** Filling in a missing value resolves the finding about it. */
export const RulesDiagram = () => {
  const { t } = useHintTranslation();
  const shirt = t('samples.shirt');
  return (
    <StepsDiagram
      label={t('rules.diagram')}
      steps={[
        {
          code: ruleCode,
          tag: t('rules.open'),
          title: t('rules.missingTitle'),
        },
        { code: titleCode, tag: t('edited'), title: shirt },
        { code: ruleCode, tag: t('rules.resolved'), title: shirt },
      ]}
    />
  );
};

/** A changed title makes a workflow tag the record. */
export const WorkflowsDiagram = () => {
  const { t } = useHintTranslation();
  return (
    <StepsDiagram
      label={t('workflows.diagram')}
      steps={[
        {
          code: titleCode,
          tag: t('edited'),
          title: t('samples.whiteShirt'),
        },
        {
          code: 'workflow',
          tag: t('workflows.runs'),
          title: t('workflows.name'),
        },
        {
          code: 'product',
          tag: t('workflows.tagged'),
          title: reviewTag,
        },
      ]}
    />
  );
};

/** Each value a field has had, with who set it. */
export const HistoryDiagram = () => {
  const { t } = useHintTranslation();
  return (
    <StepsDiagram
      label={t('history.diagram')}
      steps={[
        {
          code: titleCode,
          tag: t('translation:auth.sampleRoles.editor'),
          title: t('samples.plainShirt'),
        },
        {
          code: titleCode,
          tag: t('translation:auth.sampleRoles.admin'),
          title: t('samples.shirt'),
        },
        {
          code: titleCode,
          tag: t('translation:auth.sampleRoles.editor'),
          title: t('samples.whiteShirt'),
        },
      ]}
    />
  );
};

/** An extension runs once someone grants its permissions and enables it. */
export const ExtensionsDiagram = () => {
  const { t } = useHintTranslation();
  const name = t('extensions.name');
  return (
    <StepsDiagram
      label={t('extensions.diagram')}
      steps={[
        {
          code: 'extension',
          tag: t('extensions.installed'),
          title: name,
        },
        {
          code: 'permission',
          tag: t('extensions.granted'),
          title: 'attricat.write',
        },
        {
          code: 'extension',
          tag: t('extensions.enabled'),
          title: name,
        },
      ]}
    />
  );
};

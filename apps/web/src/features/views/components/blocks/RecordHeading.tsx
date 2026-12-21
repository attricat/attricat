import { Box, Typography } from '@mui/material';
import { useTranslation } from 'react-i18next';
import {
  PageTitle,
  type PageTitleBlueprint,
} from '../../../../components/PageTitle';
import { RecordIcon } from '../../../../components/systemIcons';
import {
  viewBlockTypes,
  type Attribute,
  type ViewDefinition,
} from '../../../records/api';
import { choiceOptions } from '../../../records/choices';
import { StatusOptionChip } from '../../../records/components/StatusOptionChip';
import { statusConfiguration } from '../../../records/status';
import { StatusValue } from '../../controls/statusControl';
import { FieldErrorBoundary } from '../boundaries/FieldErrorBoundary';
import { resolveValueRenderer } from '../registry';
import { attributeLabel } from '../../../records/recordDisplay';
import { AttributeValueText } from '../values/AttributeValueText';
import { findRecordHeading } from './RecordHeadingDefinition';

type ResolvedValue = { value: unknown };

export const RecordHeading = ({
  attributes,
  blueprint,
  compact = false,
  contextId,
  recordId,
  values,
  view,
}: {
  attributes: readonly Attribute[];
  blueprint?: PageTitleBlueprint;
  compact?: boolean;
  contextId?: string;
  recordId: string;
  values: Record<string, ResolvedValue>;
  view?: ViewDefinition;
}) => {
  const { t } = useTranslation();
  const heading = findRecordHeading(view);
  const title = heading?.children[0];
  const titleAttribute =
    title?.type === viewBlockTypes.field
      ? attributes.find((attribute) => attribute.code === title.field)
      : undefined;
  const titleValue = titleAttribute
    ? values[titleAttribute.code]?.value
    : undefined;
  const titleProps = compact
    ? ({ component: 'h2', variant: 'h4' } as const)
    : {};
  const fallback = (
    <PageTitle blueprint={blueprint} icon={RecordIcon} {...titleProps}>
      {recordId}
    </PageTitle>
  );
  if (!titleAttribute || titleValue === null || titleValue === undefined)
    return fallback;
  return (
    <Box>
      <FieldErrorBoundary
        fallbackMessage={t('views.unableToRenderRecordHeading')}
        logLabel="record heading"
      >
        <PageTitle blueprint={blueprint} icon={RecordIcon} {...titleProps}>
          <AttributeValueText attribute={titleAttribute} value={titleValue} />
        </PageTitle>
      </FieldErrorBoundary>
      {heading?.children.slice(1).map((child, index) => {
        if (child.type === viewBlockTypes.text)
          return (
            <Typography color="textSecondary" key={index}>
              {child.text}
            </Typography>
          );
        if (child.type === viewBlockTypes.field) {
          const attribute = attributes.find(
            (item) => item.code === child.field,
          );
          const value = attribute ? values[attribute.code]?.value : undefined;
          if (!attribute || value === undefined) return null;
          // Fields with their own read-only control render as they do in
          // the view body; everything else stays secondary heading text.
          const Renderer = resolveValueRenderer(child.component);
          if (Renderer)
            return (
              <FieldErrorBoundary
                fallbackMessage={t('views.unableToRenderAttribute', {
                  attribute: attributeLabel(attribute),
                })}
                key={index}
                logLabel={attributeLabel(attribute)}
              >
                <Renderer
                  attribute={attribute}
                  component={child.component}
                  contextId={contextId}
                  recordId={recordId}
                  value={value}
                />
              </FieldErrorBoundary>
            );
          const choice = choiceOptions(attribute)?.find(
            ({ code }) => code === value,
          );
          if (choice?.color)
            return (
              <StatusOptionChip
                key={index}
                label={choice.label}
                color={choice.color}
              />
            );
          const status = statusConfiguration(attribute);
          if (status)
            return <StatusValue config={status} key={index} value={value} />;
          return (
            <Typography color="textSecondary" key={index}>
              <AttributeValueText attribute={attribute} value={value} />
            </Typography>
          );
        }
        return null;
      })}
    </Box>
  );
};

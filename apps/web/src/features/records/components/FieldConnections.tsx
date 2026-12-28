import { useMemo } from 'react';
import { useTranslation } from 'react-i18next';
import { definitionConnections } from '../definitionConnections';
import { useFieldDiagnostics } from '../fieldDiagnostics';
import { FieldConnectionList } from './FieldConnectionList';
import { FieldDiagnosticSection } from './FieldDiagnosticSection';

/**
 * What the blueprint and its rules tie a field to, or nothing. It parses the
 * blueprint's definition, so it is loaded and rendered only in open details.
 */
export const FieldConnections = ({
  attributeCode,
  onReveal,
}: {
  attributeCode: string;
  onReveal?: (code: string) => void;
}) => {
  const { t } = useTranslation();
  const diagnostics = useFieldDiagnostics();
  const definition = diagnostics?.definition;
  const fromDefinition = useMemo(
    () => (definition === undefined ? [] : definitionConnections(definition)),
    [definition],
  );
  const connections = [
    ...(diagnostics?.connections ?? []),
    ...fromDefinition,
  ].filter((connection) => connection.attributeCodes.includes(attributeCode));
  if (connections.length === 0) return null;
  return (
    <FieldDiagnosticSection title={t('records.fieldDiagnostics.connections')}>
      <FieldConnectionList
        attributeCode={attributeCode}
        attributes={diagnostics?.attributes ?? []}
        connections={connections}
        onReveal={onReveal}
      />
    </FieldDiagnosticSection>
  );
};

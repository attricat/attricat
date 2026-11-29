import {
  Box,
  Tab,
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableRow,
  Tabs,
  Typography,
} from '@mui/material';
import { useState } from 'react';
import { z } from 'zod';
import { parseStrictYaml } from '../../components/yamlSyntax';
import { JsonInline } from '../../components/JsonValue';
import { useTabAccessibility } from '../../components/useTabAccessibility';
import { useTranslation } from 'react-i18next';
import type { BlueprintWithAttributes } from './api';
import { BlueprintViewsPreview } from './BlueprintViewsPreview';
import {
  blueprintKinds,
  blueprintVersionMetadataTabs as tabs,
  type BlueprintVersionMetadataTab,
} from './constants';
import { JsonMetadata } from './BlueprintMetadata';
import { isHiddenByDefault } from '../records/attributeVisibility';
import { ValueTypeLabel } from '../records/components/ValueTypeLabel';
import { EmptyValue } from '../../components/EmptyValue';
import { SectionPaper } from '../../components/SectionPaper';

export const BlueprintVersionMetadata = ({
  blueprint,
}: {
  blueprint: BlueprintWithAttributes;
}) => {
  const { t } = useTranslation();
  const tabId = useTabAccessibility();
  const [tab, setTab] = useState<BlueprintVersionMetadataTab>(tabs.attributes);
  // Publication applies to records, which a mixin does not have.
  const holdsRecords = blueprint.blueprint.kind !== blueprintKinds.mixin;
  const metadataAttributes = blueprint.attributes.filter(
    (attribute) => !isHiddenByDefault(attribute, 'metadata'),
  );

  return (
    <SectionPaper>
      <Typography component="h2" variant="h6">
        {t('blueprints.versionMetadata', {
          version: blueprint.blueprint.version,
        })}
      </Typography>
      <Tabs
        allowScrollButtonsMobile
        onChange={(_, value: BlueprintVersionMetadataTab) => setTab(value)}
        scrollButtons="auto"
        sx={{ mt: 1 }}
        value={tab}
        variant="scrollable"
      >
        <Tab
          {...tabId.tab(tabs.attributes)}
          label={t('blueprints.attributes', {
            count: metadataAttributes.length,
          })}
        />
        <Tab {...tabId.tab(tabs.views)} label={t('blueprints.views')} />
        <Tab
          {...tabId.tab(tabs.viewDefinition)}
          label={t('blueprints.viewDefinition')}
        />
        <Tab
          {...tabId.tab(tabs.recordSchema)}
          label={t('blueprints.recordSchema')}
        />
        <Tab {...tabId.tab(tabs.includes)} label={t('blueprints.includes')} />
        {holdsRecords && (
          <Tab
            {...tabId.tab(tabs.publicationPolicy)}
            label={t('blueprints.publicationPolicy')}
          />
        )}
      </Tabs>
      <Box {...tabId.panel(tab)} sx={{ mt: 2 }}>
        {tab === tabs.includes && (
          <JsonMetadata
            label={t('blueprints.includes')}
            value={blueprint.blueprint.includes}
          />
        )}
        {holdsRecords && tab === tabs.publicationPolicy && (
          <JsonMetadata
            label={t('blueprints.publicationPolicy')}
            value={{
              retain_on_edit_roles: publicationRoles(
                blueprint.blueprint.definition,
              ),
            }}
          />
        )}
        {tab === tabs.views && (
          <BlueprintViewsPreview
            attributes={blueprint.attributes}
            blueprintCode={blueprint.blueprint.code}
            definition={blueprint.blueprint.definition}
            recordSchema={blueprint.blueprint.record_schema}
            revision={blueprint.blueprint}
            views={blueprint.blueprint.views}
          />
        )}
        {tab === tabs.viewDefinition && (
          <JsonMetadata
            label={t('blueprints.views')}
            value={blueprint.blueprint.views}
          />
        )}
        {tab === tabs.recordSchema && (
          <JsonMetadata
            label={t('blueprints.recordSchema')}
            value={blueprint.blueprint.record_schema}
          />
        )}
        {tab === tabs.attributes && (
          <Box sx={{ overflowX: 'auto' }}>
            <Table size="small">
              <TableHead>
                <TableRow>
                  <TableCell>{t('blueprints.code')}</TableCell>
                  <TableCell>{t('blueprints.type')}</TableCell>
                  <TableCell>{t('blueprints.target')}</TableCell>
                  <TableCell>{t('blueprints.tags')}</TableCell>
                  <TableCell>{t('blueprints.valueSchema')}</TableCell>
                  <TableCell>{t('blueprints.context')}</TableCell>
                </TableRow>
              </TableHead>
              <TableBody>
                {metadataAttributes.map((attribute) => (
                  <TableRow key={attribute.id}>
                    <TableCell>{attribute.code}</TableCell>
                    <TableCell>
                      <ValueTypeLabel valueType={attribute.value_type} />
                    </TableCell>
                    <TableCell>
                      {attribute.target_blueprint_codes?.length
                        ? attribute.target_blueprint_codes.join(', ')
                        : (attribute.target_blueprint_code ?? <EmptyValue />)}
                      {attribute.hierarchy && ` (${attribute.hierarchy})`}
                    </TableCell>
                    <TableCell>
                      {attribute.tags?.length ? (
                        attribute.tags.join(', ')
                      ) : (
                        <EmptyValue />
                      )}
                    </TableCell>
                    <TableCell>
                      {attribute.value_schema ? (
                        <JsonInline value={attribute.value_schema} />
                      ) : (
                        <EmptyValue />
                      )}
                    </TableCell>
                    <TableCell>
                      {attribute.context_fallback} /{' '}
                      {attribute.context_editable}
                    </TableCell>
                  </TableRow>
                ))}
              </TableBody>
            </Table>
          </Box>
        )}
      </Box>
    </SectionPaper>
  );
};

const publicationPolicySchema = z.looseObject({
  publication: z.looseObject({ retain_on_edit_roles: z.array(z.string()) }),
});

const publicationRoles = (definition: string) => {
  const parsed = parseStrictYaml(definition);
  return 'data' in parsed
    ? (publicationPolicySchema.safeParse(parsed.data).data?.publication
        .retain_on_edit_roles ?? [])
    : [];
};

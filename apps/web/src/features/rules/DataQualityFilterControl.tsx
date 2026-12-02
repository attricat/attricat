import { Chip, Divider, MenuItem } from '@mui/material';
import { CircleXIcon } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { RuleFindingIcon } from '../../components/systemIcons';
import { capabilities } from '../auth/capabilities';
import { useCan } from '../auth/useCan';
import { dataQualityFilters, type DataQualityFilter } from './constants';
import { FilterMenuButton } from '../../components/FilterMenuButton';

const RemovableFilterChip = ({
  label,
  onDelete,
}: {
  label: string;
  onDelete: () => void;
}) => {
  const { t } = useTranslation();
  return (
    <Chip
      deleteIcon={
        <CircleXIcon
          aria-label={t('explorer.removeDataQualityFilter', { filter: label })}
        />
      }
      label={label}
      size="small"
      title={label}
      onDelete={onDelete}
    />
  );
};

/**
 * Filters Explorer results by data quality: by their unresolved rule
 * findings, which only viewers who may read rules see, and to records left
 * on an older blueprint revision. Each applied filter is a chip; the menu
 * offers those not applied yet.
 */
export const DataQualityFilterControl = ({
  value,
  onChange,
  outdated,
  onOutdatedChange,
}: {
  value: DataQualityFilter | undefined;
  onChange: (value: DataQualityFilter | undefined) => void;
  outdated: boolean;
  onOutdatedChange: (outdated: boolean) => void;
}) => {
  const { t } = useTranslation();
  const canReadRules = useCan(capabilities.rulesRead);
  const offersFindings = canReadRules && !value;
  return (
    <>
      {canReadRules && value && (
        <RemovableFilterChip
          label={t('explorer.dataQualityFilterChip', {
            filter: t(`explorer.dataQualityFilters.${value}`),
          })}
          onDelete={() => onChange(undefined)}
        />
      )}
      {outdated && (
        <RemovableFilterChip
          label={t('explorer.dataQualityFilterChip', {
            filter: t('explorer.dataQualityOutdated'),
          })}
          onDelete={() => onOutdatedChange(false)}
        />
      )}
      {(offersFindings || !outdated) && (
        <FilterMenuButton
          icon={RuleFindingIcon}
          label={t('explorer.dataQuality')}
        >
          {(close) => [
            ...(offersFindings
              ? Object.values(dataQualityFilters).map((filter) => (
                  <MenuItem
                    key={filter}
                    onClick={() => {
                      close();
                      onChange(filter);
                    }}
                  >
                    {t(`explorer.dataQualityFilters.${filter}`)}
                  </MenuItem>
                ))
              : []),
            ...(offersFindings && !outdated ? [<Divider key="divider" />] : []),
            ...(!outdated
              ? [
                  <MenuItem
                    key="outdated"
                    onClick={() => {
                      close();
                      onOutdatedChange(true);
                    }}
                  >
                    {t('explorer.dataQualityOutdated')}
                  </MenuItem>,
                ]
              : []),
          ]}
        </FilterMenuButton>
      )}
    </>
  );
};

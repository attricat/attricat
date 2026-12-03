import { navigationRoutes } from '../../../components/navigation';
import { Link } from '@tanstack/react-router';
import { useTranslation } from 'react-i18next';
import { lexiconText } from '../../lexicon/lexicon';

type Props = {
  blueprint?: { code: string; name: string; version: number };
  /** Shown until the blueprint has loaded. */
  label: string;
};

/**
 * Page eyebrow naming the kind of record and leading back to the record list
 * for its blueprint. The Actions menu leads to the blueprint itself.
 */
export const RecordPageEyebrow = ({ blueprint, label }: Props) => {
  const { t } = useTranslation();
  if (!blueprint) return label;
  return (
    <Link
      search={{ blueprint: blueprint.code, version: blueprint.version }}
      style={{ textDecoration: 'none' }}
      to={navigationRoutes.explore}
    >
      {t('records.seeAllOfBlueprint', {
        blueprint: lexiconText(blueprint.name),
      })}
    </Link>
  );
};

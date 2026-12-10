import { navigationRoutes } from '../../../components/navigation';
import { useQuery } from '@tanstack/react-query';
import { Link } from '@tanstack/react-router';
import { useTranslation } from 'react-i18next';
import { lexiconText } from '../../lexicon/lexicon';
import { shortcutExploreSearch } from '../../workspace/exploreNavigationSections';
import { sidebarExploreNavigationOptions } from '../../workspace/queryOptions';

type Props = {
  blueprint?: { code: string; name: string; version: number };
  /** Shown until the blueprint has loaded. */
  label: string;
};

/**
 * Page eyebrow naming the kind of record and leading back to the record list
 * for its blueprint: the locked list its shortcut opens when it has one,
 * otherwise the records of its version. The Actions menu leads to the
 * blueprint itself.
 */
export const RecordPageEyebrow = ({ blueprint, label }: Props) => {
  const { t } = useTranslation();
  const shortcuts = useQuery(sidebarExploreNavigationOptions());
  if (!blueprint) return label;
  const hasShortcut = shortcuts.data?.some(
    (item) => item.blueprint_code === blueprint.code,
  );
  return (
    <Link
      search={
        hasShortcut
          ? shortcutExploreSearch(blueprint.code)
          : { blueprint: blueprint.code, version: blueprint.version }
      }
      style={{ textDecoration: 'none' }}
      to={navigationRoutes.explore}
    >
      {t('records.seeAllOfBlueprint', {
        blueprint: lexiconText(blueprint.name),
      })}
    </Link>
  );
};

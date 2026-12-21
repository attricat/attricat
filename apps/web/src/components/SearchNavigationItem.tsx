import { SearchIcon } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { useCommandPaletteStore } from '../features/command-palette/commandPaletteStore';
import { NavigationItem } from './NavigationItem';

/**
 * Opens the command palette from the navigation footer, so searching and
 * jumping do not depend on knowing its keyboard shortcut.
 */
export const SearchNavigationItem = ({
  compact,
  onClick,
}: {
  compact: boolean;
  onClick?: () => void;
}) => {
  const { t } = useTranslation();
  const setOpen = useCommandPaletteStore((state) => state.setOpen);
  return (
    <NavigationItem
      accessibleLabel={t('navigation.searchShortcut')}
      ariaHasPopup="dialog"
      compact={compact}
      icon={<SearchIcon aria-hidden />}
      label={t('navigation.search')}
      onClick={() => {
        onClick?.();
        setOpen(true);
      }}
    />
  );
};

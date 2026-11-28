import { createFileRoute } from '@tanstack/react-router';
import { extensionManagementTabIndex } from '../../../features/extensions/constants';
import { ExtensionManagementPage } from '../../../features/extensions/ExtensionManagementPage';
import { ExtensionFailuresSection } from '../../../features/extension-failures/ExtensionFailuresSection';
import { RequireCapability } from '../../../features/auth/RequireCapability';
import { capabilities } from '../../../features/auth/capabilities';

export const Route = createFileRoute('/manage/extensions/failures')({
  component: () => (
    <ExtensionManagementPage tab={extensionManagementTabIndex.failures}>
      {/* Failures name records and carry their errors. */}
      <RequireCapability capability={capabilities.recordsRead}>
        <ExtensionFailuresSection />
      </RequireCapability>
    </ExtensionManagementPage>
  ),
});

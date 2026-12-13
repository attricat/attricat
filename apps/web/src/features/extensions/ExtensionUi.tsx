import { Box } from '@mui/material';
import { lazy, Suspense, type ComponentProps } from 'react';
import {
  defaultExtensionFrameHeight,
  extensionFramePlaceholders,
  renderingModes,
} from './constants';
import type { ExtensionFrame as ExtensionFrameComponent } from './ExtensionFrame';
import { ExtensionFrameLoading } from './ExtensionFrameLoading';

// Loaded on demand so the frame broker, native UI and its Worker runtime stay
// out of the app's initial JavaScript.
const ExtensionFrame = lazy(() =>
  import('./ExtensionFrame').then(({ ExtensionFrame }) => ({
    default: ExtensionFrame,
  })),
);
const NativeUi = lazy(() =>
  import('./native/NativeUi').then(({ NativeUi }) => ({ default: NativeUi })),
);

/**
 * A contribution's UI as its artifact declares: native UI drawn by the host
 * from the extension's Worker, or the extension's own HTML in a frame.
 */
export const ExtensionUi = (
  props: ComponentProps<typeof ExtensionFrameComponent>,
) => (
  <Suspense
    fallback={
      // Holds the same space the UI does until it is ready.
      props.placeholder === extensionFramePlaceholders.none ? null : (
        <Box sx={{ minHeight: defaultExtensionFrameHeight }}>
          <ExtensionFrameLoading />
        </Box>
      )
    }
  >
    {props.contribution.rendering === renderingModes.native ? (
      <NativeUi
        context={props.context}
        contribution={props.contribution}
        onFailure={props.onFailure}
        onReady={props.onReady}
        placeholder={props.placeholder}
        heading={props.heading}
      />
    ) : (
      <ExtensionFrame {...props} />
    )}
  </Suspense>
);

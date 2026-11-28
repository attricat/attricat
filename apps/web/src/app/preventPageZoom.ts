/**
 * Stops pinch zoom of the page in Safari, which ignores the viewport's
 * `user-scalable=no` and, on older versions, `touch-action`. Its `gesture*`
 * events are Safari-only, so other browsers are unaffected.
 */
export const preventPageZoom = (target: Pick<Document, 'addEventListener'>) => {
  const prevent = (event: Event) => event.preventDefault();
  for (const type of ['gesturestart', 'gesturechange', 'gestureend'])
    target.addEventListener(type, prevent, { passive: false });
};

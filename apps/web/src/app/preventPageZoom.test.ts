// @vitest-environment jsdom
import { expect, it } from 'vitest';
import { preventPageZoom } from './preventPageZoom';

it("cancels Safari's pinch gestures", () => {
  const target = new EventTarget();
  preventPageZoom(target);
  for (const type of ['gesturestart', 'gesturechange', 'gestureend']) {
    const event = new Event(type, { cancelable: true });
    target.dispatchEvent(event);
    expect(event.defaultPrevented).toBe(true);
  }
});

import motionTokens from '../../../../design/tokens/motion.json';

// Diagrams are drawn at their natural size in CSS pixels, so type in them
// keeps the design system's sizes. The SVG scales as a whole.
export const diagramWidth = 624;
export const diagramHeight = 360;
export const gridStep = 24;
export const nodeHeight = 72;

/** The classes `HintDiagram` animates; without motion they change nothing. */
export const motionClasses = {
  appear: 'hint-appear',
  draw: 'hint-draw',
  fade: 'hint-fade',
  travel: 'hint-travel',
  type: 'hint-type',
} as const;

/** Places a step of a diagram's one-time entrance, counted in gestures. */
export const atBeat = (beat: number) => ({
  animationDelay: `${beat * motionTokens.duration.gesture}ms`,
});

/** How long a search query takes to type, in gestures. */
export const typingBeats = 3;

const cornerRadius = 6;

/** A left-to-right connector that turns once, halfway, as on brand covers. */
export const connectorPath = (
  from: { x: number; y: number },
  to: { x: number; y: number },
) => {
  if (from.y === to.y) return `M${from.x} ${from.y}H${to.x}`;
  const middle = (from.x + to.x) / 2;
  const turn = to.y > from.y ? cornerRadius : -cornerRadius;
  return [
    `M${from.x} ${from.y}H${middle - cornerRadius}`,
    `Q${middle} ${from.y} ${middle} ${from.y + turn}`,
    `V${to.y - turn}`,
    `Q${middle} ${to.y} ${middle + cornerRadius} ${to.y}`,
    `H${to.x}`,
  ].join('');
};

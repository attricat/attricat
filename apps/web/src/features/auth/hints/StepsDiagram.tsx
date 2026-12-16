import { DiagramConnector, DiagramNode, HintDiagram } from './HintDiagram';

const nodeWidth = 184;
// Each step sits lower than the one before it, so the diagram reads as a
// sequence.
const positions = [
  { x: 1, center: 84 },
  { x: 220, center: 180 },
  { x: 439, center: 276 },
] as const;

type Step = { code: string; tag: string; title: string };

/** Three things that happen in turn; the last one is the hint's outcome. */
export const StepsDiagram = ({
  label,
  steps,
}: {
  label: string;
  steps: readonly [Step, Step, Step];
}) => (
  <HintDiagram label={label}>
    {positions.slice(1).map((to, index) => {
      const from = positions[index]!;
      return (
        <DiagramConnector
          active
          beat={index * 2 + 1}
          from={{ x: from.x + nodeWidth, y: from.center }}
          key={to.x}
          to={{ x: to.x, y: to.center }}
        />
      );
    })}
    {positions.map(({ center, x }, index) => (
      <DiagramNode
        beat={index * 2}
        center={center}
        highlighted={index === positions.length - 1}
        key={x}
        width={nodeWidth}
        x={x}
        {...steps[index]!}
      />
    ))}
  </HintDiagram>
);

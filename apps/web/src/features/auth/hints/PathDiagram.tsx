import { typingBeats } from './diagramLayout';
import {
  DiagramConnector,
  DiagramNode,
  DiagramSearchField,
  HintDiagram,
} from './HintDiagram';
import { useHintTranslation } from './useHintTranslation';

const nodeWidth = 152;
const columns = [1, 236, 471] as const;
const matchCenter = 156;
const otherCenter = 276;

type Triple = readonly [string, string, string];

/** A query follows two relationships and finds the record they start from. */
export const PathDiagram = ({
  codes,
  label,
  match,
  other,
  query,
  relationships,
}: {
  /** The blueprint of each record along the path. */
  codes: Triple;
  label: string;
  /** Titles along the path that matches, and along one that does not. */
  match: Triple;
  other: Triple;
  query: string;
  relationships: readonly [string, string];
}) => {
  const { t } = useHintTranslation();
  const rows = [
    { active: true, center: matchCenter, titles: match },
    { active: false, center: otherCenter, titles: other },
  ];
  return (
    <HintDiagram label={label}>
      <DiagramSearchField query={query} />
      {rows.map(({ active, center, titles }) => (
        <g key={center}>
          {relationships.map((relationship, index) => (
            <DiagramConnector
              active={active}
              beat={typingBeats + index * 2 + 1}
              from={{ x: columns[index]! + nodeWidth, y: center }}
              key={relationship}
              label={relationship}
              to={{ x: columns[index + 1]!, y: center }}
            />
          ))}
          {columns.map((x, index) => (
            <DiagramNode
              active={active}
              beat={typingBeats + index * 2}
              center={center}
              code={codes[index]!}
              key={x}
              title={titles[index]!}
              width={nodeWidth}
              x={x}
            />
          ))}
        </g>
      ))}
      {/* Marks the record only once its path is known to match. */}
      <DiagramNode
        beat={typingBeats + relationships.length * 2 + 1}
        center={matchCenter}
        code={codes[0]}
        highlighted
        inPlace
        tag={t('found')}
        title={match[0]}
        width={nodeWidth}
        x={columns[0]}
      />
    </HintDiagram>
  );
};

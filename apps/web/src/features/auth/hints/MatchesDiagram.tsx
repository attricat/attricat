import { typingBeats } from './diagramLayout';
import { DiagramNode, DiagramSearchField, HintDiagram } from './HintDiagram';
import { useHintTranslation } from './useHintTranslation';

const nodeWidth = 184;
const columns = [1, 220, 439] as const;
const rowCenters = [156, 276] as const;

type Candidate = { code: string; found: boolean; title: string };

/** A query and six values, of which it marks the ones it finds. */
export const MatchesDiagram = ({
  candidates,
  label,
  query,
}: {
  candidates: readonly Candidate[];
  label: string;
  query: string;
}) => {
  const { t } = useHintTranslation();
  return (
    <HintDiagram label={label}>
      <DiagramSearchField query={query} />
      {candidates.map(({ code, found, title }, index) => {
        const node = {
          center: rowCenters[Math.floor(index / columns.length)]!,
          code,
          title,
          width: nodeWidth,
          x: columns[index % columns.length]!,
        };
        return (
          <g key={`${code}:${title}`}>
            <DiagramNode beat={0} {...node} />
            {found && (
              <DiagramNode
                beat={typingBeats}
                highlighted
                inPlace
                tag={t('found')}
                {...node}
              />
            )}
          </g>
        );
      })}
    </HintDiagram>
  );
};

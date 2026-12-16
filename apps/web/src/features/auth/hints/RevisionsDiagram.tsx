import { DiagramConnector, DiagramNode, HintDiagram } from './HintDiagram';
import { useHintTranslation } from './useHintTranslation';

const nodeWidth = 208;
const revisionLeft = 1;
const recordLeft = 415;
const blueprintCode = 'product';

/** Existing records stay on their revision when a newer one is published. */
export const RevisionsDiagram = () => {
  const { t } = useHintTranslation();
  const revisions = [
    {
      beat: 0,
      center: 120,
      current: false,
      number: 2,
      records: [
        { center: 72, title: t('samples.shirt') },
        { center: 168, title: t('samples.coat') },
      ],
    },
    {
      beat: 3,
      center: 276,
      current: true,
      number: 3,
      records: [{ center: 276, title: t('samples.dress') }],
    },
  ];
  return (
    <HintDiagram label={t('revisions.diagram')}>
      {revisions.map(({ beat, center, current, number, records }) => {
        const revision = t('revisions.revision', { number });
        return (
          <g key={number}>
            {records.map((record) => (
              <DiagramConnector
                active={current}
                beat={beat + 1}
                from={{ x: revisionLeft + nodeWidth, y: center }}
                key={record.center}
                to={{ x: recordLeft, y: record.center }}
              />
            ))}
            <DiagramNode
              active={current}
              beat={beat}
              center={center}
              code={blueprintCode}
              highlighted={current}
              tag={t(current ? 'revisions.current' : 'revisions.published')}
              title={revision}
              width={nodeWidth}
              x={revisionLeft}
            />
            {records.map((record) => (
              <DiagramNode
                active={current}
                beat={beat + 2}
                center={record.center}
                code={blueprintCode}
                key={record.center}
                tag={revision}
                title={record.title}
                width={nodeWidth}
                x={recordLeft}
              />
            ))}
          </g>
        );
      })}
    </HintDiagram>
  );
};

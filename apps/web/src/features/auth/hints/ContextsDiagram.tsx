import { DiagramConnector, DiagramNode, HintDiagram } from './HintDiagram';
import { useHintTranslation } from './useHintTranslation';

const nodeWidth = 168;
const columns = [1, 228, 455] as const;

// One value per market, so these stay the same in every interface language.
const values = {
  english: 'Linen shirt',
  polish: 'Lniana koszula',
  polishShop: 'Koszula z lnu',
} as const;

const root = { code: 'default', column: 0, center: 180, title: values.english };
const poland = { code: 'PL', column: 1, center: 108, title: values.polish };
const germany = { code: 'DE', column: 1, center: 276, title: values.english };

// A context without its own value shows its parent's.
const contexts = [
  { ...root, parent: null, inherited: false },
  { ...poland, parent: root, inherited: false },
  { ...germany, parent: root, inherited: true },
  {
    code: 'PL-web',
    column: 2,
    center: 60,
    title: values.polish,
    parent: poland,
    inherited: true,
  },
  {
    code: 'PL-shop',
    column: 2,
    center: 156,
    title: values.polishShop,
    parent: poland,
    inherited: false,
  },
  {
    code: 'DE-web',
    column: 2,
    center: 276,
    title: values.english,
    parent: germany,
    inherited: true,
  },
];

/** A value set once flows down the context tree until a context overrides it. */
export const ContextsDiagram = () => {
  const { t } = useHintTranslation();
  return (
    <HintDiagram label={t('contexts.diagram')}>
      {contexts.map(
        ({ center, code, column, inherited, parent }) =>
          parent && (
            <DiagramConnector
              active={inherited}
              beat={column * 2 - 1}
              from={{
                x: columns[parent.column]! + nodeWidth,
                y: parent.center,
              }}
              key={code}
              to={{ x: columns[column]!, y: center }}
            />
          ),
      )}
      {contexts.map(({ center, code, column, inherited, title }) => (
        <DiagramNode
          active={!inherited}
          beat={column * 2}
          center={center}
          code={code}
          key={code}
          tag={t(inherited ? 'contexts.inherited' : 'contexts.ownValue')}
          title={title}
          width={nodeWidth}
          x={columns[column]!}
        />
      ))}
    </HintDiagram>
  );
};

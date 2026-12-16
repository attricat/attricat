import { MatchesDiagram } from './MatchesDiagram';
import { PathDiagram } from './PathDiagram';
import { useHintTranslation } from './useHintTranslation';

/** Every word of a query has to match. */
export const WordsDiagram = () => {
  const { t } = useHintTranslation();
  const candidate = (title: string, found: boolean) => ({
    code: 'name',
    found,
    title,
  });
  return (
    <MatchesDiagram
      candidates={[
        candidate(t('samples.shirt'), true),
        candidate(t('samples.linenTrousers'), false),
        candidate(t('samples.coat'), false),
        candidate(t('samples.silkShirt'), false),
        candidate(t('samples.whiteShirt'), true),
        candidate(t('samples.dress'), false),
      ]}
      label={t('words.diagram')}
      query={t('words.query')}
    />
  );
};

/** A query follows relationships to the record whose name it asks for. */
export const RelationshipPathDiagram = () => {
  const { t } = useHintTranslation();
  return (
    <PathDiagram
      codes={['product', 'category', 'category']}
      label={t('path.diagram')}
      match={[t('samples.shirt'), t('samples.shirts'), t('samples.summer')]}
      other={[t('samples.coat'), t('samples.coats'), t('samples.winter')]}
      query={t('path.query')}
      relationships={['category', 'parent']}
    />
  );
};

const range = { from: 40, to: 60 } as const;
const widths = [24, 40, 52, 60, 64, 140] as const;

/** A range query picks the numbers inside it. */
export const RangesDiagram = () => {
  const { t } = useHintTranslation();
  return (
    <MatchesDiagram
      candidates={widths.map((width) => ({
        code: 'width_mm',
        found: width >= range.from && width <= range.to,
        title: String(width),
      }))}
      label={t('ranges.diagram')}
      query={`width_mm:${range.from}..${range.to}`}
    />
  );
};

const skuStart = 'ABC-12';
const skus = [
  'ABC-120',
  'ABC-310',
  'ABC-125',
  'XYZ-120',
  'ABC-12-L',
  'ABC-210',
] as const;

/** A trailing asterisk matches any ending. */
export const WildcardDiagram = () => {
  const { t } = useHintTranslation();
  return (
    <MatchesDiagram
      candidates={skus.map((sku) => ({
        code: 'sku',
        found: sku.startsWith(skuStart),
        title: sku,
      }))}
      label={t('wildcard.diagram')}
      query={`sku:${skuStart}*`}
    />
  );
};

/** A path can start from the records that link to the ones searched. */
export const IncomingDiagram = () => {
  const { t } = useHintTranslation();
  const line = t('samples.orderLine');
  return (
    <PathDiagram
      codes={['order', 'order_line', 'item']}
      label={t('incoming.diagram')}
      match={['SO-1042', line, t('samples.shirt')]}
      other={['SO-1043', line, t('samples.coat')]}
      query={t('incoming.query')}
      relationships={['order', 'item']}
    />
  );
};

/** A global query also finds products through the records they link to. */
export const GlobalDiagram = () => {
  const { t } = useHintTranslation();
  return (
    <MatchesDiagram
      candidates={[
        { code: 'name', found: true, title: t('samples.redScarf') },
        { code: 'color', found: true, title: t('samples.red') },
        { code: 'family', found: false, title: t('samples.winterSet') },
        { code: 'name', found: false, title: t('samples.blueScarf') },
        { code: 'color', found: false, title: t('samples.green') },
        { code: 'family', found: true, title: t('samples.redSet') },
      ]}
      label={t('global.diagram')}
      query={t('global.query')}
    />
  );
};

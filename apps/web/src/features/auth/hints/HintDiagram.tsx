import { Box, useTheme } from '@mui/material';
import { SearchIcon } from 'lucide-react';
import type { ReactNode } from 'react';
import colors from '../../../../design/tokens/colors.json';
import motionTokens from '../../../../design/tokens/motion.json';
import radius from '../../../../design/tokens/radius.json';
import typography from '../../../../design/tokens/typography.json';
import { monoFontFamily } from '../../../app/theme';
import { compactIconSize } from '../../../components/iconSizes';
import {
  atBeat,
  connectorPath,
  diagramHeight,
  diagramWidth,
  motionClasses,
  nodeHeight,
  typingBeats,
} from './diagramLayout';

const gestureMs = motionTokens.duration.gesture;
const easing = `cubic-bezier(${motionTokens.easing.standard.join(', ')})`;
const nodePadding = 16;
const firstBaseline = 28;
const secondBaseline = 52;
const travellerRadius = 4;

const useDiagramColors = () => colors[useTheme().palette.mode];

/**
 * The frame of a hint's diagram. Its parts are drawn in their final state and
 * play one entrance into it, so reduced motion simply shows the result.
 */
export const HintDiagram = ({
  children,
  label,
}: {
  children: ReactNode;
  label: string;
}) => (
  <Box
    aria-label={label}
    component="svg"
    role="img"
    sx={{
      '@keyframes hint-appear': {
        from: { opacity: 0, transform: 'translateY(8px)' },
      },
      '@keyframes hint-fade': { from: { opacity: 0 } },
      '@keyframes hint-draw': { from: { strokeDashoffset: 1 } },
      '@keyframes hint-travel': {
        '0%': { offsetDistance: '0%', opacity: 1 },
        '90%': { opacity: 1 },
        '100%': { offsetDistance: '100%', opacity: 0 },
      },
      '@keyframes hint-type': { from: { clipPath: 'inset(0 100% 0 0)' } },
      display: 'block',
      fontFamily: typography.families.sans,
      height: '100%',
      width: '100%',
      [`& .${motionClasses.draw}`]: { strokeDasharray: 1 },
      [`& .${motionClasses.travel}`]: { opacity: 0 },
      '@media (prefers-reduced-motion: no-preference)': {
        [`& .${motionClasses.appear}`]: {
          animation: `hint-appear ${gestureMs}ms ${easing} backwards`,
        },
        [`& .${motionClasses.fade}`]: {
          animation: `hint-fade ${gestureMs}ms ${easing} backwards`,
        },
        [`& .${motionClasses.draw}`]: {
          animation: `hint-draw ${gestureMs}ms ${easing} backwards`,
        },
        // Not filled backwards: the dot stays hidden until it sets off.
        [`& .${motionClasses.travel}`]: {
          animation: `hint-travel ${gestureMs}ms ${easing}`,
        },
        [`& .${motionClasses.type}`]: {
          animation: `hint-type ${typingBeats * gestureMs}ms backwards`,
        },
      },
    }}
    viewBox={`0 0 ${diagramWidth} ${diagramHeight}`}
  >
    {children}
  </Box>
);

/** A flat node: a mono identifier and a tag above the node's title. */
export const DiagramNode = ({
  active = false,
  beat,
  center,
  code,
  highlighted = false,
  inPlace = false,
  tag,
  title,
  width,
  x,
}: {
  /** Outlined as part of the path the hint is about. */
  active?: boolean;
  beat: number;
  /** The vertical centre, where connectors meet the node. */
  center: number;
  code: string;
  /** Filled as the node the hint leads to. */
  highlighted?: boolean;
  /** Fades in without moving, to change a node already drawn there. */
  inPlace?: boolean;
  tag?: string;
  title: string;
  width: number;
  x: number;
}) => {
  const c = useDiagramColors();
  const y = center - nodeHeight / 2;
  return (
    <g
      className={inPlace ? motionClasses.fade : motionClasses.appear}
      style={atBeat(beat)}
    >
      <rect
        fill={highlighted ? c.action.selected : c.background.surface}
        height={nodeHeight}
        rx={radius.small}
        stroke={active || highlighted ? c.brand.primary : c.border.default}
        width={width}
        x={x}
        y={y}
      />
      <text
        fill={c.text.secondary}
        fontFamily={monoFontFamily}
        fontSize={typography.roles.code.size}
        x={x + nodePadding}
        y={y + firstBaseline}
      >
        {code}
      </text>
      {tag && (
        <text
          fill={active || highlighted ? c.brand.primary : c.text.secondary}
          fontSize={typography.roles.caption.size}
          textAnchor="end"
          x={x + width - nodePadding}
          y={y + firstBaseline}
        >
          {tag}
        </text>
      )}
      <text
        fill={c.text.primary}
        fontSize={typography.roles.body.size}
        fontWeight={typography.roles.label.weight}
        x={x + nodePadding}
        y={y + secondBaseline}
      >
        {title}
      </text>
    </g>
  );
};

/** A connector that draws itself; an active one carries a dot along it. */
export const DiagramConnector = ({
  active = false,
  beat,
  from,
  label,
  to,
}: {
  active?: boolean;
  beat: number;
  from: { x: number; y: number };
  label?: string;
  to: { x: number; y: number };
}) => {
  const c = useDiagramColors();
  const path = connectorPath(from, to);
  return (
    <g>
      <path
        className={motionClasses.draw}
        d={path}
        fill="none"
        pathLength={1}
        stroke={active ? c.brand.primary : c.border.strong}
        strokeWidth={active ? 2 : 1.5}
        style={atBeat(beat)}
      />
      {active && (
        <circle
          className={motionClasses.travel}
          fill={c.brand.primary}
          r={travellerRadius}
          style={{ ...atBeat(beat), offsetPath: `path("${path}")` }}
        />
      )}
      {label && (
        <text
          className={motionClasses.appear}
          fill={c.text.secondary}
          fontFamily={monoFontFamily}
          fontSize={typography.roles.code.size}
          style={atBeat(beat)}
          textAnchor="middle"
          x={(from.x + to.x) / 2}
          y={from.y - 8}
        >
          {label}
        </text>
      )}
    </g>
  );
};

const searchFieldTop = 24;
const searchFieldHeight = 48;

/** A search field whose query types itself. */
export const DiagramSearchField = ({ query }: { query: string }) => {
  const c = useDiagramColors();
  const middle = searchFieldTop + searchFieldHeight / 2;
  return (
    <g>
      <rect
        fill={c.background.surface}
        height={searchFieldHeight}
        rx={radius.control}
        stroke={c.brand.primary}
        width={diagramWidth - 2}
        x={1}
        y={searchFieldTop}
      />
      <SearchIcon
        color={c.text.secondary}
        size={compactIconSize}
        x={nodePadding}
        y={middle - compactIconSize / 2}
      />
      <text
        className={motionClasses.type}
        dominantBaseline="central"
        fill={c.text.primary}
        fontFamily={monoFontFamily}
        fontSize={typography.roles.body.size}
        style={{ animationTimingFunction: `steps(${query.length})` }}
        x={nodePadding * 2 + compactIconSize}
        y={middle}
      >
        {query}
      </text>
    </g>
  );
};

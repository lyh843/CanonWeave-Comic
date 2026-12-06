import type { ComicBubble, ComicPage, ComicPanel, ComicRect } from "@/lib/ipc";

type Shape = ComicPanel["shape"];
export type OutlinePoint = [number, number];
export type PanelOutline = [OutlinePoint, OutlinePoint, OutlinePoint, OutlinePoint];
export type LayoutSlot = { rect: ComicRect; shape?: Shape };
type Preset = { id: string; label: string; slots: LayoutSlot[] };
type Row = { widths: number[]; weight?: number };

const MARGIN = 0.04;
const GUTTER = 0.02;
const ROW_GAP = 0.015;
const SLANT = 0.2;
const row = (...widths: number[]): Row => ({ widths });

function grid(id: string, label: string, ...rows: Row[]): Preset {
  const freeHeight = 1 - 2 * MARGIN - (rows.length - 1) * ROW_GAP;
  const weights = rows.reduce((sum, r) => sum + (r.weight ?? 1), 0);
  let y = MARGIN;
  const slots = rows.flatMap(({ widths, weight = 1 }) => {
    const height = freeHeight * weight / weights;
    const freeWidth = 1 - 2 * MARGIN - (widths.length - 1) * GUTTER;
    const units = widths.reduce((sum, value) => sum + value, 0);
    let x = MARGIN;
    const cells = widths.map((value) => {
      const width = freeWidth * value / units;
      const rect = { x, y, width, height };
      x += width + GUTTER;
      return { rect };
    });
    y += height + ROW_GAP;
    return cells;
  });
  return { id, label, slots };
}

const diagonalHeight = (1 - 2 * MARGIN - ROW_GAP) / (2 - SLANT);
const diagonal: Preset = {
  id: "diagonal", label: "斜切双格", slots: [
    { rect: { x: MARGIN, y: MARGIN, width: 1 - 2 * MARGIN, height: diagonalHeight }, shape: "slantEnd" },
    { rect: { x: MARGIN, y: 1 - MARGIN - diagonalHeight, width: 1 - 2 * MARGIN, height: diagonalHeight }, shape: "slantStart" },
  ],
};

export const PRESETS: Preset[] = [
  grid("splash", "整页大格", row(1)),
  grid("two-stack", "上下双格", row(1), row(1)),
  grid("two-side", "左右双格", row(1, 1)),
  diagonal,
  grid("three-stack", "三段分镜", row(1), row(1), row(1)),
  grid("three-opening", "大格开场", { widths: [1], weight: 1.3 }, row(2, 1)),
  grid("three-ending", "大格收尾", row(1, 2), { widths: [1], weight: 1.3 }),
  grid("four-grid", "经典四格", row(1, 1), row(1, 1)),
  grid("four-opening", "通栏开场", { widths: [1], weight: 1.25 }, row(1, 1, 1)),
  grid("five-center", "中段通栏", row(1, 1), row(1), row(1, 1)),
  grid("five-opening", "大格开场", { widths: [1], weight: 1.4 }, row(1, 1), row(1, 1)),
  grid("six-grid", "三排双格", row(1, 1), row(1, 1), row(1, 1)),
  grid("six-focus", "首尾通栏", row(1), row(2, 1), row(1, 2), row(1)),
  grid("seven-grid", "中段三格", row(1, 1), row(1, 1, 1), row(1, 1)),
  grid("seven-ending", "通栏收尾", row(1, 1, 1), row(1, 1, 1), { widths: [1], weight: 1.2 }),
  grid("eight-grid", "四排双格", row(1, 1), row(1, 1), row(1, 1), row(1, 1)),
  grid("eight-focus", "宽窄交错", row(1, 1, 1), row(2, 1), row(1, 1, 1)),
];

export const PANEL_COUNTS = Array.from({ length: 8 }, (_, i) => i + 1);

export const newPanel = (rect: ComicRect): ComicPanel => ({
  id: crypto.randomUUID(), purpose: "", shot: "medium", description: "", castIds: [],
  rect, cropX: 0.5, cropY: 0.5, zoom: 1, bubbles: [], selectedRenderId: null,
});

export function slotsFor(preset: Preset, rtl: boolean): LayoutSlot[] {
  return rtl
    ? preset.slots.map(({ rect, shape }) => ({ rect: { ...rect, x: 1 - rect.x - rect.width }, shape }))
    : preset.slots;
}

// Same corners as Rust's panel_outline, in local 0–1 coordinates.
export function localCorners(shape: Shape): PanelOutline {
  return [[0, shape === "slantStart" ? SLANT : 0], [1, 0],
    [1, shape === "slantEnd" ? 1 - SLANT : 1], [0, 1]];
}

export function panelCorners(panel: ComicPanel): PanelOutline {
  const c = panel.corners;
  // Rust rejects non-finite coordinates before returning a saved page.
  const point = ([x, y]: [number | null, number | null]): OutlinePoint => [x ?? 0, y ?? 0];
  return c ? [point(c[0]), point(c[1]), point(c[2]), point(c[3])] : localCorners(panel.shape);
}

function mapCorners(points: PanelOutline, transform: (point: OutlinePoint) => OutlinePoint): PanelOutline {
  return [transform(points[0]), transform(points[1]), transform(points[2]), transform(points[3])];
}

export function pageCorners(panel: ComicPanel): PanelOutline {
  const r = panel.rect;
  return mapCorners(panelCorners(panel), ([x, y]) => [r.x + x * r.width, r.y + y * r.height]);
}

export function outlineGeometry(points: PanelOutline): { rect: ComicRect; corners: PanelOutline } | null {
  const xs = points.map(([x]) => x);
  const ys = points.map(([, y]) => y);
  const x = Math.min(...xs);
  const y = Math.min(...ys);
  const width = Math.max(...xs) - x;
  const height = Math.max(...ys) - y;
  if (width < 0.02 || height < 0.02) return null;
  const corners = mapCorners(points, ([px, py]) => [(px - x) / width, (py - y) / height]);
  for (let i = 0; i < 4; i++) {
    const [ax, ay] = corners[i];
    const [bx, by] = corners[(i + 1) % 4];
    const [cx, cy] = corners[(i + 2) % 4];
    if ((bx - ax) * (cy - by) - (by - ay) * (cx - bx) <= 0.00001) return null;
  }
  return { rect: { x, y, width, height }, corners };
}

export function pageLayoutKey(page: ComicPage): string {
  const rect = ({ x, y, width, height }: ComicRect) => [x, y, width, height];
  return JSON.stringify(page.panels.map((p) => [p.id, rect(p.rect), p.shape ?? null, p.corners ?? null,
    p.bubbles.map((b) => [b.id, rect(b.rect), b.kind, b.style ?? null, b.tailX, b.tailY, b.vertical, b.fontSize]),
  ]));
}

const clamp = (n: number, max = 1) => Math.max(0, Math.min(max, n));

function reflowBubble(b: ComicBubble, from: ComicRect, to: ComicRect): ComicBubble {
  if (from.x === to.x && from.y === to.y && from.width === to.width && from.height === to.height) return b;
  const wx = to.width / from.width;
  const hy = to.height / from.height;
  const width = Math.max(0.02, clamp(b.rect.width * wx));
  const height = Math.max(0.02, clamp(b.rect.height * hy));
  const x = (value: number) => to.x + (value - from.x) * wx;
  const y = (value: number) => to.y + (value - from.y) * hy;
  return { ...b, rect: { x: clamp(x(b.rect.x), 1 - width), y: clamp(y(b.rect.y), 1 - height), width, height },
    tailX: clamp(x(b.tailX)), tailY: clamp(y(b.tailY)) };
}

export function applySlots(page: ComicPage, slots: LayoutSlot[]): ComicPanel[] {
  if (slots.length < page.panels.length) return page.panels;
  return slots.map(({ rect, shape }, i) => {
    const panel = page.panels[i];
    return panel
      ? { ...panel, rect: { ...rect }, shape, corners: undefined, bubbles: panel.bubbles.map((b) => reflowBubble(b, panel.rect, rect)) }
      : { ...newPanel({ ...rect }), shape };
  });
}

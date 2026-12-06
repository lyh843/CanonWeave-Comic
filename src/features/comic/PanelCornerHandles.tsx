import { useRef, useState, type PointerEvent } from "react";
import type { ComicPanel } from "@/lib/ipc";
import { outlineGeometry, pageCorners, type OutlinePoint, type PanelOutline } from "./comicLayout";

const labels = ["左上角", "右上角", "右下角", "左下角"];
const keySteps: Record<string, OutlinePoint> = {
  ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1],
};
const clamp = (value: number) => Math.max(0, Math.min(1, value));

export function PanelCornerHandles({ panel, onCommit }: {
  panel: ComicPanel;
  onCommit: (points: PanelOutline) => void;
}) {
  const frame = useRef<HTMLDivElement>(null);
  const dragging = useRef<{ pointer: number; points: PanelOutline; offset: OutlinePoint } | null>(null);
  const [draft, setDraft] = useState<PanelOutline | null>(null);
  const original = pageCorners(panel);
  const points = draft ?? original;

  const pointerPoint = (event: PointerEvent<HTMLButtonElement>): OutlinePoint => {
    const box = frame.current!.getBoundingClientRect();
    return [(event.clientX - box.left) / box.width, (event.clientY - box.top) / box.height];
  };
  const move = (from: PanelOutline, index: number, [x, y]: OutlinePoint) => {
    const next: PanelOutline = [...from];
    next[index] = [clamp(x), clamp(y)];
    return outlineGeometry(next) ? next : from;
  };
  const release = (pointer: number, commit: boolean) => {
    if (dragging.current?.pointer !== pointer) return;
    const result = dragging.current.points;
    dragging.current = null;
    setDraft(null);
    if (commit && result.some(([x, y], i) => x !== original[i][0] || y !== original[i][1])) onCommit(result);
  };

  return (
    <div className="comic-corner-overlay" ref={frame} role="group" aria-label="分格四角">
      <svg viewBox="0 0 100 100" preserveAspectRatio="none" aria-hidden="true">
        <polygon points={points.map(([x, y]) => `${x * 100},${y * 100}`).join(" ")} vectorEffect="non-scaling-stroke" />
      </svg>
      {points.map(([x, y], i) => (
        <button key={i} type="button" aria-label={`拖动${labels[i]}`} title={`拖动${labels[i]}（也可用方向键）`}
          style={{ left: `${x * 100}%`, top: `${y * 100}%` }}
          onPointerDown={(event) => {
            if (event.button !== 0 || dragging.current) return;
            const [px, py] = pointerPoint(event);
            dragging.current = { pointer: event.pointerId, points: original, offset: [x - px, y - py] };
            event.currentTarget.setPointerCapture(event.pointerId);
          }}
          onPointerMove={(event) => {
            const drag = dragging.current;
            if (drag?.pointer !== event.pointerId) return;
            const [px, py] = pointerPoint(event);
            drag.points = move(drag.points, i, [px + drag.offset[0], py + drag.offset[1]]);
            setDraft(drag.points);
          }}
          onPointerUp={(event) => release(event.pointerId, true)}
          onPointerCancel={(event) => release(event.pointerId, false)}
          onLostPointerCapture={(event) => release(event.pointerId, false)}
          onKeyDown={(event) => {
            const step = keySteps[event.key];
            if (!step || dragging.current) return;
            event.preventDefault();
            const delta = event.shiftKey ? 0.01 : 0.002;
            const next = move(original, i, [x + step[0] * delta, y + step[1] * delta]);
            if (next !== original) onCommit(next);
          }} />
      ))}
    </div>
  );
}

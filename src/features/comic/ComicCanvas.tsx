import { useEffect, useRef, useState } from "react";
import { Circle, Layer, Shape, Stage, Transformer } from "react-konva";
import type Konva from "konva";
import { ipc, type ComicEpisode, type ComicRect } from "@/lib/ipc";
import { localCorners, panelCorners, type PanelOutline } from "./comicLayout";
import { PanelCornerHandles } from "./PanelCornerHandles";

export function ComicCanvas({
  document,
  pageId,
  selectedId,
  editable,
  editingCorners,
  onSelect,
  onRect,
  onTail,
  onCorners,
  onError,
}: {
  document: ComicEpisode;
  pageId: string;
  selectedId: string | null;
  editable: boolean;
  editingCorners: boolean;
  onSelect: (id: string) => void;
  onRect: (id: string, rect: ComicRect) => void;
  onTail: (x: number, y: number) => void;
  onCorners: (points: PanelOutline) => void;
  onError: (message: string) => void;
}) {
  const container = useRef<HTMLDivElement>(null);
  const transformer = useRef<Konva.Transformer>(null);
  const layer = useRef<Konva.Layer>(null);
  const [width, setWidth] = useState(540);
  const [svg, setSvg] = useState("");
  const [loading, setLoading] = useState(false);
  const page = document.pages.find((p) => p.id === pageId);
  const height = (width * 1700) / 1200;

  useEffect(() => {
    if (!container.current) return;
    const observer = new ResizeObserver(([entry]) =>
      setWidth(Math.max(120, Math.min(720, entry.contentRect.width))),
    );
    observer.observe(container.current);
    return () => observer.disconnect();
  }, []);

  useEffect(() => {
    let active = true;
    setLoading(true);
    const timer = window.setTimeout(() => {
      void ipc
        .comicPreview(document, pageId)
        .then((value) => {
          if (active)
            setSvg(
              `data:image/svg+xml;charset=utf-8,${encodeURIComponent(value)}`,
            );
        })
        .catch((error: unknown) => {
          if (active) onError(String(error));
        })
        .finally(() => {
          if (active) setLoading(false);
        });
    }, 220);
    return () => {
      active = false;
      window.clearTimeout(timer);
    };
  }, [document, pageId, onError]);

  useEffect(() => {
    const node = layer.current?.findOne(
      (item: Konva.Node) => item.getAttr("objectId") === selectedId,
    );
    transformer.current?.nodes(node && editable && !editingCorners ? [node] : []);
  }, [selectedId, editable, editingCorners, page, width]);

  const commit = (node: Konva.Node, id: string) => {
    const w = Math.min(
      1,
      Math.max(0.04, (node.width() * node.scaleX()) / width),
    );
    const h = Math.min(
      1,
      Math.max(0.03, (node.height() * node.scaleY()) / height),
    );
    node.scale({ x: 1, y: 1 });
    onRect(id, {
      x: Math.max(0, Math.min(1 - w, node.x() / width)),
      y: Math.max(0, Math.min(1 - h, node.y() / height)),
      width: w,
      height: h,
    });
  };
  const objects = page
    ? [...page.panels, ...page.panels.flatMap((p) => p.bubbles)]
    : [];
  const bubble = page?.panels.flatMap((p) => p.bubbles).find((b) => b.id === selectedId);
  const hasTail = bubble?.kind === "speech" || (bubble?.kind === "thought" && bubble.style === "cloud");
  const cornerPanel = editingCorners ? page?.panels.find((p) => p.id === selectedId) : undefined;
  return (
    <div className="comic-canvas-wrap" ref={container}>
      <div
        className="comic-paper"
        style={{ width, height }}
        aria-label="漫画页面画布"
        aria-busy={loading}
      >
        {svg ? (
          <img
            src={svg}
            alt={page?.title || "漫画页预览"}
            className="comic-page-image"
            draggable={false}
          />
        ) : (
          <div className="comic-preview-loading">正在排版…</div>
        )}
        {editable && (
          <Stage width={width} height={height} className="comic-canvas-overlay">
            <Layer ref={layer}>
              {objects.map((object) => (
                <Shape
                  key={object.id}
                  objectId={object.id}
                  x={object.rect.x * width}
                  y={object.rect.y * height}
                  width={object.rect.width * width}
                  height={object.rect.height * height}
                  stroke={selectedId === object.id && !cornerPanel ? "#087f8c" : "transparent"}
                  strokeWidth={2}
                  fill="rgba(0,0,0,0.001)"
                  sceneFunc={(ctx, shape) => {
                    ctx.beginPath();
                    const corners = "bubbles" in object ? panelCorners(object) : localCorners(undefined);
                    corners.forEach(([x, y], i) => {
                      const px = x * shape.width();
                      const py = y * shape.height();
                      if (i === 0) ctx.moveTo(px, py);
                      else ctx.lineTo(px, py);
                    });
                    ctx.closePath();
                    ctx.fillStrokeShape(shape);
                  }}
                  draggable={!editingCorners}
                  listening={!editingCorners || "bubbles" in object}
                  onClick={() => onSelect(object.id)}
                  onTap={() => onSelect(object.id)}
                  onDragStart={() => onSelect(object.id)}
                  onDragEnd={(event) => commit(event.target, object.id)}
                  onTransformEnd={(event) => commit(event.target, object.id)}
                />
              ))}
              <Transformer
                ref={transformer}
                rotateEnabled={false}
                flipEnabled={false}
                borderStroke="#087f8c"
                anchorStroke="#087f8c"
                anchorFill="white"
                anchorSize={9}
                boundBoxFunc={(oldBox, newBox) =>
                  newBox.width < 20 || newBox.height < 20 ? oldBox : newBox
                }
              />
              {bubble && hasTail && !editingCorners && (
                <Circle key={bubble.id} x={bubble.tailX * width} y={bubble.tailY * height} radius={5}
                  fill="#fff" stroke="#087f8c" strokeWidth={2} draggable
                  dragBoundFunc={({ x, y }) => ({ x: Math.max(0, Math.min(width, x)), y: Math.max(0, Math.min(height, y)) })}
                  onDragEnd={({ target }) => onTail(target.x() / width, target.y() / height)} />
              )}
            </Layer>
          </Stage>
        )}
        {editable && cornerPanel && <PanelCornerHandles key={cornerPanel.id} panel={cornerPanel} onCommit={onCorners} />}
      </div>
    </div>
  );
}

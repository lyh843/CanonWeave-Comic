import { useState } from "react";
import { Button, Field } from "@/components/ui";
import type { ComicBubble, ComicPage, ComicPanel } from "@/lib/ipc";
import { localCorners, PANEL_COUNTS, PRESETS, slotsFor, type LayoutSlot } from "./comicLayout";

const BUBBLE_STYLES = [
  ["oval", "椭圆"], ["rounded", "圆角框"], ["burst", "爆炸形"],
  ["cloud", "云朵形"], ["whisper", "虚线椭圆"], ["box", "方框"],
] as const;

export function BubbleStylePicker({ bubble, disabled, onChange }: {
  bubble: ComicBubble;
  disabled: boolean;
  onChange: (value: ComicBubble["style"]) => void;
}) {
  return (
    <Field label="气泡样式">
      <select className="comic-select" aria-label="气泡样式" value={bubble.style ?? ""} disabled={disabled}
        onChange={(event) => onChange(BUBBLE_STYLES.find(([id]) => id === event.target.value)?.[0])}>
        <option value="">跟随气泡类型{bubble.kind === "sfx" ? "（无框）" : ""}</option>
        {BUBBLE_STYLES.map(([id, label]) => <option key={id} value={id}>{label}</option>)}
      </select>
    </Field>
  );
}

export function LayoutControls({ page, rtl, bubble, panel, editingCorners, disabled, onToggleCorners, onResetCorners, onApply, onSelect, onStyle, onConfirm }: {
  page: ComicPage;
  rtl: boolean;
  bubble?: ComicBubble;
  panel?: ComicPanel;
  editingCorners: boolean;
  disabled: boolean;
  onToggleCorners: () => void;
  onResetCorners: () => void;
  onApply: (slots: LayoutSlot[]) => void;
  onSelect: (id: string) => void;
  onStyle: (style: ComicBubble["style"]) => void;
  onConfirm: () => void;
}) {
  const [choice, setChoice] = useState<number | null>(null);
  const currentCount = page.panels.length;
  const count = Math.max(choice ?? 1, currentCount);
  const bubbles = page.panels.flatMap((panel, i) => panel.bubbles.map((item, j) => ({ item, panel: i + 1, index: j + 1 })));
  return (
    <>
      <section className="comic-settings-fields" aria-label="分格版式">
        <div className="comic-property-heading">
          <h2>画面布局</h2>
          <span className="comic-muted">{page.layoutReviewed ? "已确认" : "待确认"}</span>
        </div>
        {currentCount <= PANEL_COUNTS.length ? (
          <>
            <Field label="版式格数">
              <select className="comic-select" aria-label="版式格数" value={count} disabled={disabled}
                onChange={(event) => setChoice(Number(event.target.value))}>
                {PANEL_COUNTS.map((n) => <option key={n} value={n} disabled={n < currentCount}>{n} 格</option>)}
              </select>
            </Field>
            <div className="comic-layout-presets">
              {PRESETS.filter((p) => p.slots.length === count).map((preset) => {
                const slots = slotsFor(preset, rtl);
                return (
                  <button key={preset.id} type="button" disabled={disabled} onClick={() => onApply(slots)}>
                    <svg viewBox="0 0 100 142" aria-hidden="true">
                      {slots.map(({ rect, shape }, i) => (
                        <g key={i}>
                          <polygon points={localCorners(shape).map(([x, y]) =>
                            `${(rect.x + x * rect.width) * 100},${(rect.y + y * rect.height) * 142}`).join(" ")} />
                          <text x={(rect.x + rect.width / 2) * 100} y={(rect.y + rect.height / 2) * 142}>{i + 1}</text>
                        </g>
                      ))}
                    </svg>
                    {preset.label}
                  </button>
                );
              })}
            </div>
            <p className="comic-muted">选版式后还能在画布上微调。换版会保留已有分镜和选稿；增加格数会补空格，减少格数请先手动移除不需要的分格。</p>
          </>
        ) : <p className="comic-muted">当前页有 {currentCount} 格，超过基础预设范围，可在画布上手动布局。</p>}
      </section>
      <section className="comic-settings-fields" aria-label="分格轮廓">
        <div className="comic-action-row">
          <Button size="sm" aria-pressed={editingCorners} disabled={disabled || !currentCount} onClick={onToggleCorners}>
            {editingCorners ? "完成四角调整" : "调整分格四角"}
          </Button>
          {editingCorners && <Button size="sm" disabled={disabled || !(panel?.shape || panel?.corners)} onClick={onResetCorners}>恢复矩形</Button>}
        </div>
        {editingCorners && (
          <>
            <Field label="调整分格">
              <select className="comic-select" aria-label="调整分格" value={panel?.id ?? ""} disabled={disabled}
                onChange={(event) => onSelect(event.target.value)}>
                <option value="" disabled>选择分格…</option>
                {page.panels.map((p, i) => <option key={p.id} value={p.id}>第 {i + 1} 格</option>)}
              </select>
            </Field>
            <p className="comic-muted">拖动画布上的四角改变边线，也可用方向键微调。若要斜切两格之间的留白，请分别调整相邻两格的边线。</p>
          </>
        )}
      </section>
      <section className="comic-settings-fields" aria-label="本页气泡布局">
        <h3>本页气泡</h3>
        {bubbles.length > 0 ? (
          <Field label="选择气泡">
            <select className="comic-select" aria-label="选择气泡" value={bubble?.id ?? ""} disabled={disabled || editingCorners}
              onChange={(event) => onSelect(event.target.value)}>
              <option value="" disabled>选择气泡…</option>
              {bubbles.map(({ item, panel, index }) => (
                <option key={item.id} value={item.id}>第 {panel} 格 · {Array.from(item.text).slice(0, 24).join("") || `气泡 ${index}`}</option>
              ))}
            </select>
          </Field>
        ) : <p className="comic-muted">本页还没有气泡。可在「分镜」中选格添加，绘制之后也能回来排字。</p>}
        {bubble && <BubbleStylePicker bubble={bubble} disabled={disabled} onChange={onStyle} />}
      </section>
      <Button size="sm" tone="primary" disabled={disabled || !currentCount || page.layoutReviewed} onClick={onConfirm}>
        确认布局并保存
      </Button>
    </>
  );
}

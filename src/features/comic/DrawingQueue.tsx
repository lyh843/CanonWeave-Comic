import { useState } from "react";
import { Button } from "@/components/ui";
import type { ComicQueueItem } from "@/lib/ipc";

const queueStatus: Record<string, string> = {
  ready: "可入队",
  trial: "待试画",
  description: "缺画面描述",
  running: "已入队",
  review: "有画面待选",
};

export function DrawingQueue({ items, disabled, onOpenPanel, onQueue }: {
  items: ComicQueueItem[];
  disabled: boolean;
  onOpenPanel: (pageId: string, panelId: string) => void;
  onQueue: (selections: { panelId: string; inputHash: string }[]) => Promise<void>;
}) {
  const [selected, setSelected] = useState<Record<string, string>>({});
  const ready = items.filter((item) => item.status === "ready");
  const selections = ready.filter((item) => selected[item.panelId] === item.inputHash)
    .map(({ panelId, inputHash }) => ({ panelId, inputHash }));
  const trials = new Map<string, ComicQueueItem["trials"][number]>();
  for (const item of items) {
    for (const trial of item.trials) {
      trials.set(JSON.stringify([trial.panelId, trial.label]), trial);
    }
  }
  if (!items.length) return null;
  return (
    <section className="comic-settings-fields" aria-label="绘制与重绘清单">
      <h3>绘制与重绘清单</h3>
      {trials.size > 0 && (
        <div className="comic-settings-fields">
          <span className="comic-muted">待确认试画</span>
          {[...trials.values()].map((trial) => (
            <Button key={JSON.stringify([trial.panelId, trial.label])} size="sm"
              onClick={() => onOpenPanel(trial.pageId, trial.panelId)}>
              {trial.label}
            </Button>
          ))}
        </div>
      )}
      <div className="comic-action-row">
        <Button size="sm" disabled={disabled || !ready.length}
          onClick={() => setSelected(Object.fromEntries(ready.map((item) => [item.panelId, item.inputHash])))}>
          勾选全部就绪分格
        </Button>
        <Button size="sm" tone="primary" disabled={disabled || !selections.length}
          onClick={() => void onQueue(selections)}>
          {selections.length ? `确认入队（${selections.length} 格）` : "确认入队"}
        </Button>
      </div>
      {items.map((item) => (
        <div key={item.panelId} className="comic-check">
          <div className="comic-source-row">
            {item.status === "ready" && (
              <input type="checkbox" aria-label={`勾选${item.location}`} disabled={disabled}
                checked={selected[item.panelId] === item.inputHash}
                onChange={(event) => {
                  const checked = event.target.checked;
                  setSelected((current) => ({ ...current, [item.panelId]: checked ? item.inputHash : "" }));
                }} />
            )}
            <button type="button" onClick={() => onOpenPanel(item.pageId, item.panelId)}>
              {item.location}
            </button>
            <strong>{queueStatus[item.status]}</strong>
          </div>
          <span>{item.reason}</span>
        </div>
      ))}
    </section>
  );
}

import type { ComicEpisode } from "@/lib/ipc";
import { pageLayoutKey } from "./comicLayout";

type RecordValue = Record<string, unknown>;
type Side = "draft" | "saved";
const isRecord = (value: unknown): value is RecordValue => value !== null && typeof value === "object" && !Array.isArray(value);
const collectionLabels = { pages: "页", panels: "格", bubbles: "气泡", cast: "角色" };
const fields: Record<string, string> = {
  title: "标题", hook: "翻页钩子", description: "画面描述", text: "气泡文字", rect: "位置与轮廓",
  script: "脚本", speaker: "说话人", purpose: "叙事目的", shot: "景别", readingDirection: "阅读方向",
  cast: "角色档案", style: "样式", pages: "分页", panels: "分格", bubbles: "气泡", asset: "取景",
  castIds: "出场角色", outlineId: "章纲", references: "引用资料", tailX: "气泡尾巴", tailY: "气泡尾巴",
  appearance: "外貌", outfit: "服装", name: "姓名", kind: "气泡类型", fontSize: "字号", vertical: "排字方向",
};

function equal(a: unknown, b: unknown): boolean {
  if (a === b) return true;
  if (Array.isArray(a) && Array.isArray(b)) return a.length === b.length && a.every((item, i) => equal(item, b[i]));
  return isRecord(a) && isRecord(b)
    && [...new Set([...Object.keys(a), ...Object.keys(b)])].every((key) => equal(a[key], b[key]));
}

function byId(value: unknown[]): Map<string, RecordValue> | null {
  const result = new Map<string, RecordValue>();
  for (const item of value) {
    if (!isRecord(item) || typeof item.id !== "string" || result.has(item.id)) return null;
    result.set(item.id, item);
  }
  return result;
}

/** Reapply edits to the latest document without discarding concurrent unrelated edits. */
export function mergeComicDraft(base: ComicEpisode, draft: ComicEpisode, saved: ComicEpisode, prefer: Side = "draft") {
  const conflicts = new Set<string>();
  function merge(a: unknown, b: unknown, c: unknown, location: string, key = ""): unknown {
    if (equal(b, a)) return c;
    if (equal(c, a) || equal(b, c)) return b;
    const conflict = () => {
      conflicts.add(location || "本话");
      return prefer === "draft" ? b : c;
    };
    if (isRecord(a) && isRecord(b) && isRecord(c) && key !== "rect") {
      const result: RecordValue = {};
      const grouped: Record<string, string[]> = key === "panels"
        ? { rect: ["rect", "shape", "corners"], asset: ["cropX", "cropY", "zoom"] }
        : key === "bubbles" ? { tailX: ["tailX", "tailY"] } : {};
      const groupedKeys = new Set(Object.values(grouped).flat());
      for (const [field, group] of Object.entries(grouped)) {
        const values = [a, b, c].map((object) => group.map((name) => object[name]));
        const resolved = merge(values[0], values[1], values[2], `${location} · ${fields[field]}`, field) as unknown[];
        group.forEach((name, i) => { if (resolved[i] !== undefined) result[name] = resolved[i]; });
      }
      for (const field of new Set([...Object.keys(a), ...Object.keys(b), ...Object.keys(c)])) {
        if (groupedKeys.has(field)) continue;
        const child = [location, fields[field] ?? field].filter(Boolean).join(" · ");
        const value = merge(a[field], b[field], c[field], child, field);
        if (value !== undefined) result[field] = value;
      }
      return result;
    }
    if (key in collectionLabels && Array.isArray(a) && Array.isArray(b) && Array.isArray(c)) {
      const original = byId(a), ours = byId(b), latest = byId(c);
      if (original && ours && latest) {
        const ids = [...original.keys()], draftIds = [...ours.keys()], savedIds = [...latest.keys()];
        const separateAppends = equal(ids, draftIds.slice(0, ids.length)) && equal(ids, savedIds.slice(0, ids.length));
        const order = equal(ids, draftIds) ? savedIds : equal(ids, savedIds) || equal(draftIds, savedIds) ? draftIds
          : separateAppends ? [...new Set([...savedIds, ...draftIds])] : null;
        // A removal and an edit of the removed item cannot both be applied.
        const removalConflicts = ids.some((id) => (!ours.has(id) && latest.has(id) && !equal(latest.get(id), original.get(id)))
          || (!latest.has(id) && ours.has(id) && !equal(ours.get(id), original.get(id))));
        if (!order || removalConflicts) return conflict();
        return order.map((id, i) => {
          const parent = location.split(" · ").slice(0, -1).join(" · ");
          const label = `第 ${i + 1} ${collectionLabels[key as keyof typeof collectionLabels]}`;
          return merge(original.get(id), ours.get(id), latest.get(id), parent ? `${parent} · ${label}` : label, key);
        });
      }
    }
    return conflict();
  }

  const doc = merge({ ...base, revision: saved.revision, updatedAt: saved.updatedAt },
    { ...draft, revision: saved.revision, updatedAt: saved.updatedAt }, saved, "") as ComicEpisode;
  // Review applies to the exact geometry that was seen by the reviewer.
  return { doc: { ...doc, pages: doc.pages.map((page) => ({
    ...page,
    layoutReviewed: !!page.layoutReviewed && [draft, saved].some((source) => {
      const match = source.pages.find((p) => p.id === page.id);
      return match?.layoutReviewed && pageLayoutKey(match) === pageLayoutKey(page);
    }),
  })) }, conflicts: [...conflicts] };
}

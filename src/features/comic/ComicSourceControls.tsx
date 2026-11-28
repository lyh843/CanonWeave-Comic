import { Field } from "@/components/ui";
import type { ComicChapterSource, ComicReference, ComicReferenceOption } from "@/lib/ipc";

export function ChapterSourceSelect({ chapters, value, onChange }: {
  chapters: ComicChapterSource[];
  value: string;
  onChange: (chapter?: ComicChapterSource) => void;
}) {
  const missing = value && !chapters.some((chapter) => chapter.id === value);
  return (
    <Field label="关联章节大纲">
      <select
        aria-label="关联章节大纲"
        className="comic-select"
        value={value}
        onChange={(e) => onChange(chapters.find((chapter) => chapter.id === e.target.value))}
      >
        <option value="">不关联 · 手写本话脚本</option>
        {missing && <option value={value}>原关联章纲不可用（可解除）</option>}
        {chapters.map((chapter) => <option key={chapter.id} value={chapter.id}>{chapter.label}</option>)}
      </select>
      {!chapters.length && <span className="comic-muted">确认卷章骨架中的章节后，可在这里关联。</span>}
    </Field>
  );
}

const kindLabel = { knowledge: "知识库", promise: "伏笔", event: "时间线" };
const referenceKey = (ref: ComicReference) => `${ref.kind}:${ref.id}`;

export function EpisodeReferences({ options, selected, onChange }: {
  options: ComicReferenceOption[];
  selected: ComicReference[];
  onChange: (next: ComicReference[]) => void;
}) {
  return (
    <details className="comic-source-box">
      <summary>本话资料 · 已引用 {selected.length} / 12</summary>
      <p className="comic-muted">选入本话用到的场景、道具、伏笔或时间线事件，生成分镜时会读取最新内容。</p>
      {selected.map((item) => {
        const key = referenceKey(item);
        const option = options.find((option) => referenceKey(option.reference) === key);
        return (
          <div className="comic-source-row" key={key}>
            <span title={option?.summary}>{option?.title ?? `${kindLabel[item.kind]}资料已不可用`}</span>
            <button type="button" aria-label={`移除引用 ${option?.title ?? kindLabel[item.kind]}`} onClick={() => onChange(selected.filter((ref) => referenceKey(ref) !== key))}>移除</button>
          </div>
        );
      })}
      <select
        className="comic-select"
        aria-label="引用本话资料"
        disabled={selected.length >= 12 || !options.length}
        value=""
        onChange={(e) => {
          const option = options.find((option) => referenceKey(option.reference) === e.target.value);
          if (option) onChange([...selected, option.reference]);
        }}
      >
        <option value="">{options.length ? "＋ 引用项目资料" : "暂无可引用的项目资料"}</option>
        {(Object.keys(kindLabel) as ComicReference["kind"][]).map((kind) => {
          const remaining = options.filter(({ reference }) => reference.kind === kind && !selected.some((ref) => referenceKey(ref) === referenceKey(reference)));
          return remaining.length > 0 && (
            <optgroup key={kind} label={kindLabel[kind]}>
              {remaining.map((option) => <option key={referenceKey(option.reference)} value={referenceKey(option.reference)}>{option.title}</option>)}
            </optgroup>
          );
        })}
      </select>
    </details>
  );
}

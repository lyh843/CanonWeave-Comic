import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { listen } from "@tauri-apps/api/event";
import {
  ArrowDown,
  ArrowUp,
  Check,
  ChevronLeft,
  ChevronRight,
  Download,
  Eye,
  ImagePlus,
  LayoutPanelTop,
  LoaderCircle,
  MessageCircle,
  Pencil,
  Plus,
  Redo2,
  RefreshCw,
  Save,
  Settings2,
  ShieldCheck,
  Square,
  Trash2,
  Undo2,
  Users,
  Wand2,
  X,
} from "lucide-react";
import { Button, Field, Input, Modal, Textarea } from "@/components/ui";
import {
  ipc,
  type Candidate,
  type ComicBubble,
  type ComicCast,
  type ComicCheck,
  type ComicEpisode,
  type ComicPage as Page,
  type ComicPanel,
  type ComicProjectSources,
  type ComicRect,
  type ComicQueueItem,
  type ComicRender,
  type ComicVisualState,
  type ComicVisualUpdate,
} from "@/lib/ipc";
import { useAppStore } from "@/stores/ui";
import { ComicCanvas } from "./ComicCanvas";
import { DrawingQueue } from "./DrawingQueue";
import { BubbleStylePicker, LayoutControls } from "./LayoutControls";
import { mergeComicDraft } from "./comicDraft";
import { applySlots, newPanel, outlineGeometry, pageLayoutKey, panelCorners, PANEL_COUNTS, PRESETS, slotsFor, type LayoutSlot, type PanelOutline } from "./comicLayout";
import { ChapterSourceSelect, EpisodeReferences } from "./ComicSourceControls";
import { ImageModelSettings as ImageSettings } from "@/features/settings/ImageModelSettings";
import "./comic.css";

const uid = () => crypto.randomUUID();
function newPage(index: number, count = 3, rtl = true): Page {
  const page: Page = {
    id: uid(),
    title: `第 ${index} 页`,
    hook: "",
    layoutReviewed: false,
    panels: [],
  };
  const preset = PRESETS.find((preset) => preset.slots.length === count);
  if (preset) page.panels = applySlots(page, slotsFor(preset, rtl));
  return page;
}
const blank = (): ComicEpisode => ({
  id: "",
  title: "第一话",
  script: "",
  style: "黑白漫画，清晰墨线、网点，高对比，电影感分镜",
  readingDirection: "rtl",
  cast: [],
  pages: [],
  revision: 0,
  updatedAt: "",
});
const message = (error: unknown) =>
  error instanceof Error ? error.message : String(error);
class DraftNeedsResolution extends Error {}

const isRevisionConflict = (e: unknown) =>
  /这一话已被其他操作修改|分镜版本已变化/.test(message(e));
const appendedPageIds = (candidate: Candidate): string[] =>
  Array.isArray(candidate.payload.storyboardAppend?.pageIds) ? candidate.payload.storyboardAppend.pageIds : [];
const scopedStoryboard = (candidate: Candidate) => !!candidate.payload.storyboardPage?.pageId || appendedPageIds(candidate).length > 0;

export function ComicPage() {
  const [episodes, setEpisodes] = useState<ComicEpisode[]>([]);
  const [doc, setDoc] = useState<ComicEpisode | null>(null);
  const [saved, setSaved] = useState("");
  const [conflictingVersion, setConflictingVersion] = useState<ComicEpisode | null>(null);
  const [pageId, setPageId] = useState("");
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [renders, setRenders] = useState<ComicRender[]>([]);
  const [candidates, setCandidates] = useState<Candidate[]>([]);
  const [candidateOrder, setCandidateOrder] = useState<string[]>([]);
  const [queue, setQueue] = useState<{ episodeId: string; items: ComicQueueItem[] } | null>(null);
  const [checks, setChecks] = useState<ComicCheck[]>([]);
  const [visual, setVisual] = useState<{ episodeId: string; state: ComicVisualState } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  const [tab, setTab] = useState<"panel" | "episode" | "layout" | "cast" | "checks">(
    "panel",
  );
  const [preview, setPreview] = useState(false);
  const [cornerEdit, setCornerEdit] = useState(false);
  const [settings, setSettings] = useState(false);
  const [newOpen, setNewOpen] = useState(false);
  const [newTitle, setNewTitle] = useState("第一话");
  const [newOutlineId, setNewOutlineId] = useState("");
  const [sources, setSources] = useState<ComicProjectSources | null>(null);
  const [sourcesError, setSourcesError] = useState<string | null>(null);
  const [storyboardOpen, setStoryboardOpen] = useState(false);
  const [pageCount, setPageCount] = useState(2);
  const [instruction, setInstruction] = useState("");
  const [finishEpisode, setFinishEpisode] = useState(true);
  const [exports, setExports] = useState<string[]>([]);
  const undo = useRef<ComicEpisode[]>([]);
  const redo = useRef<ComicEpisode[]>([]);
  const setDirty = useAppStore((s) => s.setComicDirty);
  const notify = useAppStore((s) => s.notify);
  const project = useAppStore((s) => s.project);
  const dirty = doc !== null && JSON.stringify(doc) !== saved;
  const latest = episodes.find((episode) => episode.id === doc?.id);
  const hasBatchCandidates = candidates.filter(scopedStoryboard).length > 1;
  const selectedCandidates = candidateOrder.flatMap((id) => {
    const candidate = candidates.find((item) => item.id === id && item.payload.id === doc?.id);
    return candidate && scopedStoryboard(candidate) ? [candidate] : [];
  });
  const conflictBaseline = conflictingVersion && latest && latest.revision > conflictingVersion.revision
    ? latest : conflictingVersion;
  const saveConflict = doc && saved && conflictBaseline
    ? mergeComicDraft(JSON.parse(saved), doc, conflictBaseline) : null;
  const page = doc?.pages.find((p) => p.id === pageId) ?? doc?.pages[0];
  const pageIndex = doc?.pages.findIndex((p) => p.id === page?.id) ?? 0;
  const panel = page?.panels.find(
    (p) => p.id === selectedId || p.bubbles.some((b) => b.id === selectedId),
  );
  const visualState = visual?.episodeId === doc?.id ? visual?.state : undefined;
  const bubble = panel?.bubbles.find((b) => b.id === selectedId);
  const object = bubble ?? panel;
  const currentRenders = renders.filter((r) => r.panelId === panel?.id);
  const linkedChapter = sources?.chapters.find((chapter) => chapter.id === doc?.outlineId);

  const install = useCallback(
    (value: ComicEpisode) => {
      setDoc(value);
      setSaved(JSON.stringify(value));
      setConflictingVersion(null);
      setDirty(false);
      undo.current = [];
      redo.current = [];
      setPageId((current) =>
        value.pages.some((p) => p.id === current)
          ? current
          : (value.pages[0]?.id ?? ""),
      );
    },
    [setDirty],
  );
  const refresh = useCallback(async (eid?: string) => {
    const list = await ipc.comicEpisodes();
    setEpisodes(list);
    if (eid) {
      const [jobs, pending, issues, visualState, items] = await Promise.all([
        ipc.comicRenders(eid),
        ipc.candidateList("pending", "comic_storyboard"),
        ipc.comicChecks(eid),
        ipc.comicVisualState(eid),
        ipc.comicQueueItems(eid),
      ]);
      setRenders(jobs);
      setCandidates(pending.filter((c) => c.payload.id === eid));
      setChecks(issues);
      setQueue({ episodeId: eid, items });
      setVisual({ episodeId: eid, state: visualState });
    }
    return list;
  }, []);

  useEffect(() => {
    let alive = true;
    setLoading(true);
    void refresh()
      .then((list) => {
        if (alive) {
          if (list[0]) install(list[0]);
          else {
            setDoc(null);
            setSaved("");
          }
        }
      })
      .catch((e: unknown) => {
        if (alive) setError(message(e));
      })
      .finally(() => {
        if (alive) setLoading(false);
      });
    return () => {
      alive = false;
    };
  }, [refresh, install, project?.project.activeBranchId]);

  useEffect(() => {
    let alive = true;
    setSources(null);
    setSourcesError(null);
    void ipc.comicProjectSources().then(
      (value) => { if (alive) setSources(value); },
      (e: unknown) => { if (alive) setSourcesError(message(e)); },
    );
    return () => { alive = false; };
  }, [project?.project.id, project?.project.activeBranchId]);

  useEffect(() => {
    setDirty(dirty);
    return () => setDirty(false);
  }, [dirty, setDirty]);
  useEffect(() => {
    const beforeUnload = (event: BeforeUnloadEvent) => {
      if (dirty) {
        event.preventDefault();
        event.returnValue = "";
      }
    };
    window.addEventListener("beforeunload", beforeUnload);
    return () => window.removeEventListener("beforeunload", beforeUnload);
  }, [dirty]);
  useEffect(() => {
    if (!doc?.id) return;
    let alive = true;
    const update = () => {
      void refresh(doc.id).catch((e: unknown) => {
        if (alive) setError(message(e));
      });
    };
    update();
    let off: (() => void) | undefined;
    void listen<{ episodeId: string; error?: string }>(
      "comic://changed",
      (event) => {
        if (event.payload.episodeId === doc.id && alive) {
          update();
          if (event.payload.error) setError(event.payload.error);
        }
      },
    ).then((unlisten) => {
      if (alive) off = unlisten;
      else unlisten();
    });
    const timer = window.setInterval(update, 5000);
    return () => {
      alive = false;
      off?.();
      window.clearInterval(timer);
    };
  }, [doc?.id, refresh]);

  useEffect(() => {
    if (!dirty && !busy && latest && doc && latest.revision > doc.revision) {
      install(latest);
      setExports([]);
    }
  }, [dirty, busy, latest, doc, install]);

  const edit = (fn: (draft: ComicEpisode) => void) => {
    if (!doc || busy) return;
    undo.current = [...undo.current.slice(-29), doc];
    redo.current = [];
    const next = structuredClone(doc);
    fn(next);
    const reviewed = new Map(doc.pages.filter((p) => p.layoutReviewed).map((p) => [p.id, p]));
    for (const page of next.pages) {
      const before = reviewed.get(page.id);
      if (before && (doc.readingDirection !== next.readingDirection || pageLayoutKey(before) !== pageLayoutKey(page))) {
        page.layoutReviewed = false;
      }
    }
    setDoc(next);
    setExports([]);
  };
  const patchPanel = (patch: Partial<ComicPanel>) =>
    edit((next) => {
      const p = next.pages
        .find((p) => p.id === page?.id)
        ?.panels.find((p) => p.id === panel?.id);
      if (p) Object.assign(p, patch);
    });
  const patchBubble = (patch: Partial<ComicBubble>) =>
    edit((next) => {
      const b = next.pages
        .flatMap((p) => p.panels)
        .flatMap((p) => p.bubbles)
        .find((b) => b.id === bubble?.id);
      if (b) Object.assign(b, patch);
    });
  const importProjectCharacter = (id: string) => {
    const source = sources?.characters.find((person) => person.id === id);
    if (!source || doc?.cast.some((profile) => profile.sourceCharacterId === id)) return;
    const previous = [...episodes].filter((ep) => ep.id !== doc?.id)
      .sort((a, b) => b.updatedAt.localeCompare(a.updatedAt))
      .flatMap((ep) => ep.cast)
      .find((profile) => profile.sourceCharacterId === id && profile.appearance.trim());
    edit((next) => {
      const matches = next.cast.filter((profile) => !profile.sourceCharacterId && profile.name === source.canonicalName);
      if (matches.length === 1) {
        matches[0].sourceCharacterId = id;
      } else {
        next.cast.push({ id: uid(), name: source.canonicalName, appearance: previous?.appearance ?? "", outfit: "", sourceCharacterId: id });
      }
    });
  };
  const startNew = () => {
    setNewOutlineId("");
    setNewTitle("第一话");
    setNewOpen(true);
  };
  const rectChange = (id: string, rect: ComicRect) =>
    edit((next) => {
      const p = next.pages.flatMap((p) => p.panels).find((p) => p.id === id);
      if (p) p.rect = rect;
      else {
        const b = next.pages
          .flatMap((p) => p.panels)
          .flatMap((p) => p.bubbles)
          .find((b) => b.id === id);
        if (b) b.rect = rect;
      }
    });
  const run = async (key: string, action: () => Promise<void>) => {
    setBusy(key);
    setError(null);
    try {
      await action();
    } catch (e) {
      if (!(e instanceof DraftNeedsResolution)) setError(message(e));
    } finally {
      setBusy(null);
    }
  };
  const acceptStoryboards = (items: Candidate[]) =>
    run("accept", async () => {
      if (!doc || !items.length) return;
      if (dirty) throw new Error("请先保存当前修改，再确认分镜候选。");
      const accepted: Candidate[] = [];
      const conflicts: string[] = [];
      for (const candidate of items) {
        try {
          await ipc.candidateAccept(candidate.id);
          accepted.push(candidate);
        } catch (cause) {
          conflicts.push(message(cause));
        }
      }
      const list = await refresh(doc.id);
      const updated = list.find((episode) => episode.id === doc.id);
      if (updated && accepted.length) {
        install(updated);
        setCandidateOrder((order) => order.filter((id) => !accepted.some((candidate) => candidate.id === id)));
        if (!conflicts.length) {
          const first = accepted[0];
          const wanted = first.payload.storyboardPage?.pageId ?? appendedPageIds(first)[0];
          const target = updated.pages.find((p) => p.id === wanted)
            ?? updated.pages.find((p) => !doc.pages.some((old) => old.id === p.id))
            ?? updated.pages.find((p) => !p.layoutReviewed) ?? updated.pages[0];
          if (target) {
            setPageId(target.id);
            setSelectedId(target.panels[0]?.id ?? null);
            setPreview(false);
            setTab("layout");
          }
        }
        await useAppStore.getState().refreshProject();
        if (items.length > 1) notify(`已确认 ${accepted.length} 份分镜候选`);
      }
      if (conflicts.length) setError(`${items.length > 1 ? `${conflicts.length} 份候选未确认：` : ""}${[...new Set(conflicts)].join("；")}`);
    });
  const persist = async (draft = doc) => {
    if (!draft) return null;
    let value: ComicEpisode;
    try {
      value = await ipc.comicSave(draft);
    } catch (error) {
      if (!saved || !isRevisionConflict(error)) throw error;
      const base: ComicEpisode = JSON.parse(saved);
      const newer = (await ipc.comicEpisodes()).find((episode) => episode.id === draft.id);
      if (!newer || newer.revision <= base.revision || base.id !== draft.id) throw error;
      const merged = mergeComicDraft(base, draft, newer);
      if (merged.conflicts.length) {
        setConflictingVersion(newer);
        throw new DraftNeedsResolution();
      }
      try {
        value = await ipc.comicSave(merged.doc);
      } catch (retryError) {
        if (isRevisionConflict(retryError)) throw new Error("这一话刚又有更新，草稿仍保留，请再点一次保存。");
        throw retryError;
      }
    }
    install(value);
    await refresh(value.id);
    return value;
  };
  const resolveDraft = (prefer: "draft" | "saved") => {
    if (busy || !doc || !saved || !conflictBaseline) return;
    const merged = mergeComicDraft(JSON.parse(saved), doc, conflictBaseline, prefer);
    install(conflictBaseline);
    setDoc(merged.doc);
    setError(null);
    setExports([]);
    notify("草稿已与最新版本合并，请检查后保存");
  };
  const save = () =>
    run("save", async () => {
      await persist();
      notify("漫画分镜已保存");
    });
  const ensureSaved = async () => (dirty ? persist() : doc);
  const confirmLayout = () =>
    run("layout", async () => {
      if (!doc || !page?.panels.length) return;
      const value = await persist({ ...doc, pages: doc.pages.map((p) => p.id === page.id ? { ...p, layoutReviewed: true } : p) });
      await useAppStore.getState().refreshProject();
      if (value?.pages.find((p) => p.id === page.id)?.layoutReviewed) notify("本页画面布局已确认");
      else notify("已合并并保存，请检查更新后的版式，再确认布局");
    });
  const applyLayout = (slots: LayoutSlot[]) => {
    if (!page || slots.length < page.panels.length) return;
    const panels = applySlots(page, slots);
    edit((next) => {
      const target = next.pages.find((p) => p.id === page.id);
      if (target) target.panels = panels;
    });
    if (!object) setSelectedId(panels[0]?.id ?? null);
  };
  const editCorners = (points: PanelOutline) => {
    if (!panel) return;
    const geometry = outlineGeometry(points);
    if (geometry) patchPanel({ ...geometry, shape: undefined });
  };
  const toggleCornerEdit = () => {
    if (!cornerEdit) setSelectedId(panel?.id ?? page?.panels[0]?.id ?? null);
    setCornerEdit(!cornerEdit);
  };
  const updateVisual = (update: ComicVisualUpdate) =>
    run("visual", async () => {
      const value = await ensureSaved();
      if (!value) return;
      const result = await ipc.comicVisualUpdate(value.id, update);
      setVisual({ episodeId: value.id, state: result });
      await refresh(value.id);
      setExports([]);
      notify(update.kind === "approveTrial" ? "已确认这格试画" : "角色视觉设置已保存");
    });
  const importReference = async (castId: string) => {
    try {
      const path = await open({
        multiple: false,
        filters: [{ name: "角色参考图", extensions: ["png", "jpg", "jpeg", "webp"] }],
      });
      if (typeof path === "string") await updateVisual({ kind: "importReference", castId, path });
    } catch (error) {
      setError(message(error));
    }
  };
  const switchEpisode = (id: string) => {
    if (dirty && !window.confirm("放弃未保存修改并切换话？")) return;
    const value = episodes.find((e) => e.id === id);
    if (value) {
      install(value);
      setSelectedId(null);
      setExports([]);
    }
  };
  const addPage = (count: number) =>
    edit((next) => {
      const p = newPage(
        next.pages.length + 1,
        count,
        next.readingDirection === "rtl",
      );
      next.pages.push(p);
      setPageId(p.id);
      setSelectedId(p.panels[0]?.id ?? null);
      setPreview(false);
      setTab("layout");
    });
  const remove = () => {
    if (
      !object ||
      !window.confirm(
        bubble ? "删除这个气泡？" : "删除这一格及其气泡？画面历史仍会保留。",
      )
    )
      return;
    edit((next) => {
      const p = next.pages.find((p) => p.id === page?.id);
      if (!p) return;
      if (bubble) {
        const target = p.panels.find((p) => p.id === panel?.id);
        if (target)
          target.bubbles = target.bubbles.filter((b) => b.id !== bubble.id);
      } else p.panels = p.panels.filter((p) => p.id !== panel?.id);
    });
    setSelectedId(null);
  };
  const makeBubble = () => {
    if (!panel) return;
    const r = panel.rect;
    const b: ComicBubble = {
      id: uid(),
      kind: "speech",
      speaker: "",
      text: "",
      rect: {
        x: Math.min(0.73, r.x + 0.025),
        y: Math.min(0.85, r.y + 0.025),
        width: Math.min(0.24, r.width * 0.7),
        height: 0.1,
      },
      fontSize: 26,
      vertical: false,
      tailX: r.x + r.width / 2,
      tailY: r.y + r.height / 2,
    };
    patchPanel({ bubbles: [...panel.bubbles, b] });
    setSelectedId(b.id);
  };
  const renderPanel = () =>
    run("render", async () => {
      const value = await ensureSaved();
      if (value && panel) {
        await ipc.comicRender(value.id, panel.id);
        await refresh(value.id);
      }
    });
  const acceptArt = (render: ComicRender) =>
    run("select", async () => {
      const value = await ensureSaved();
      if (!value) return;
      if (render.reviewStatus === "accepted" || !render.candidateId) await ipc.comicSelect(render.id);
      else if (render.candidateId)
        await ipc.candidateAccept(render.candidateId);
      const list = await refresh(value.id);
      const updated = list.find((e) => e.id === value.id);
      if (updated) install(updated);
      await useAppStore.getState().refreshProject();
      notify("画面已选用");
    });
  const importArt = () =>
    run("import", async () => {
      const value = await ensureSaved();
      if (!value || !panel) return;
      const path = await open({
        multiple: false,
        filters: [{ name: "图片", extensions: ["png", "jpg", "jpeg", "webp"] }],
      });
      if (typeof path === "string") {
        await ipc.comicImport(value.id, panel.id, path);
        await refresh(value.id);
      }
    });
  const openPanel = (pageId: string, panelId: string) => {
    setPreview(false);
    setPageId(pageId);
    setSelectedId(panelId);
    setTab("panel");
  };
  const reportError = useCallback((value: string) => setError(value), []);

  if (loading)
    return (
      <div className="comic-loading">
        <LoaderCircle size={18} className="animate-spin" /> 正在载入漫画项目
      </div>
    );
  return (
    <div className="comic-workspace">
      <header className="comic-toolbar">
        <div className="comic-title">
          <LayoutPanelTop size={19} />
          <h1>漫画工坊</h1>
          <span>
            {doc
              ? `${doc.pages.length} 页 · ${dirty ? "未保存" : `版本 ${doc.revision}`}`
              : ""}
          </span>
        </div>
        <div className="comic-toolbar-actions">
          <IconButton
            label="撤销"
            disabled={!undo.current.length || !!busy}
            onClick={() => {
              if (!doc) return;
              const previous = undo.current.pop();
              if (previous) {
                redo.current.push(doc);
                setDoc(previous);
              }
            }}
          >
            <Undo2 size={16} />
          </IconButton>
          <IconButton
            label="重做"
            disabled={!redo.current.length || !!busy}
            onClick={() => {
              if (!doc) return;
              const next = redo.current.pop();
              if (next) {
                undo.current.push(doc);
                setDoc(next);
              }
            }}
          >
            <Redo2 size={16} />
          </IconButton>
          <IconButton
            label={preview ? "编辑页面" : "阅读预览"}
            active={preview}
            disabled={!doc}
            onClick={() => setPreview(!preview)}
          >
            {preview ? <Pencil size={16} /> : <Eye size={16} />}
          </IconButton>
          <Button
            size="sm"
            icon={<Wand2 size={14} />}
            title={dirty ? "请先保存漫画草稿" : "把当前漫画位置带到创作助手"}
            disabled={dirty || !!busy}
            onClick={() => {
              const context = doc ? `漫画《${doc.title}》（话 ID：${doc.id}）${page ? `，第 ${pageIndex + 1} 页（页 ID：${page.id}）` : ""}${panel ? `，当前格（格 ID：${panel.id}）` : ""}。\n` : "";
              const store = useAppStore.getState();
              store.setAgentDraft(`${context}任务：`);
              store.setNav("agent");
            }}
          >
            交给 AI
          </Button>
          <Button size="sm" icon={<Settings2 size={14} />} onClick={() => setSettings(true)}>生图设置</Button>
          <Button
            size="sm"
            icon={<Save size={14} />}
            tone="primary"
            disabled={!dirty || !!busy}
            onClick={() => void save()}
          >
            保存
          </Button>
          <select
            className="comic-select comic-export-select"
            aria-label="导出漫画"
            value=""
            disabled={!doc || !!busy}
            onChange={(event) => {
              const format = event.target.value as "png" | "pdf";
              if (!format) return;
              void run("export", async () => {
                const value = await ensureSaved();
                if (value) {
                  setExports(await ipc.comicExport(value.id, format));
                  notify("漫画已导出");
                }
              });
            }}
          >
            <option value="">导出…</option>
            <option value="png">PNG 成页</option>
            <option value="pdf">PDF 全话</option>
          </select>
        </div>
      </header>
      {error && (
        <div className="comic-banner" role="alert">
          <span>{error}</span>
          <IconButton label="关闭错误" onClick={() => setError(null)}>
            <X size={14} />
          </IconButton>
        </div>
      )}
      {saveConflict && (
        <div className="comic-banner comic-conflict" role="alert">
          <div>
            <strong>{saveConflict.conflicts.length ? "这几个位置也有新的已保存改动，当前草稿仍保留：" : "当前草稿已不再与最新版本冲突。"}</strong>
            {saveConflict.conflicts.length > 0 && (
              <div>{saveConflict.conflicts.slice(0, 5).join("、")}{saveConflict.conflicts.length > 5 ? ` 等 ${saveConflict.conflicts.length} 处` : ""}</div>
            )}
          </div>
          <div className="comic-action-row">
            {saveConflict.conflicts.length ? (
              <>
                <Button size="sm" disabled={!!busy} onClick={() => resolveDraft("draft")}>冲突处用我的草稿</Button>
                <Button size="sm" disabled={!!busy} onClick={() => resolveDraft("saved")}>冲突处用已保存版</Button>
              </>
            ) : <Button size="sm" disabled={!!busy} onClick={() => resolveDraft("draft")}>合并到当前草稿</Button>}
          </div>
        </div>
      )}
      {exports.length > 0 && (
        <div className="comic-export-result">
          <Download size={14} />
          <span>
            已导出 {exports.length} 个文件：{exports[0]}
          </span>
        </div>
      )}
      {busy && (
        <div className="comic-operation" role="status">
          <LoaderCircle size={13} className="animate-spin" />
          {busy === "storyboard"
            ? "正在生成分镜候选…"
            : busy === "export"
              ? "正在导出…"
              : "正在处理…"}
        </div>
      )}

      {!doc ? (
        <div className="comic-empty">
          <LayoutPanelTop size={42} strokeWidth={1.2} />
          <h2>第一话</h2>
          <Button
            tone="primary"
            icon={<Plus size={15} />}
            onClick={startNew}
          >
            新建漫画话
          </Button>
        </div>
      ) : (
        <div className="comic-columns">
          <aside className="comic-pages">
            <div className="comic-sidebar-heading">
              <select
                className="comic-select"
                aria-label="当前话"
                value={doc.id}
                onChange={(e) => switchEpisode(e.target.value)}
              >
                {episodes.map((e) => (
                  <option key={e.id} value={e.id}>
                    {e.title}
                  </option>
                ))}
              </select>
              <IconButton
                label="新建漫画话"
                disabled={!!busy}
                 onClick={startNew}
              >
                <Plus size={16} />
              </IconButton>
            </div>
            <div className="comic-page-list">
              {doc.pages.map((p, index) => (
                <button
                  key={p.id}
                  className={`comic-page-thumb ${p.id === page?.id ? "is-active" : ""}`}
                  onClick={() => {
                    setPageId(p.id);
                    setSelectedId(p.panels[0]?.id ?? null);
                  }}
                  aria-label={`第 ${index + 1} 页`}
                >
                  <div className="comic-thumb-paper">
                    {p.panels.map((panel, i) => (
                      <span
                        key={panel.id}
                        className={panel.selectedRenderId ? "has-art" : ""}
                        style={{
                          left: `${panel.rect.x * 100}%`,
                          top: `${panel.rect.y * 100}%`,
                          width: `${panel.rect.width * 100}%`,
                          height: `${panel.rect.height * 100}%`,
                          clipPath: panel.shape || panel.corners ? `polygon(${panelCorners(panel).map(([x, y]) => `${x * 100}% ${y * 100}%`).join(",")})` : undefined,
                        }}
                      >
                        {i + 1}
                      </span>
                    ))}
                  </div>
                  <span className="comic-thumb-caption">
                    <strong>{String(index + 1).padStart(2, "0")}</strong>
                    <span>
                      {p.panels.filter((p) => p.selectedRenderId).length}/
                      {p.panels.length} 格
                    </span>
                  </span>
                </button>
              ))}
            </div>
            <div className="comic-page-add">
              <select
                className="comic-select"
                aria-label="添加漫画页"
                value=""
                disabled={!!busy}
                onChange={(e) => {
                  if (e.target.value) addPage(Number(e.target.value));
                }}
              >
                <option value="">＋ 添加页面</option>
                {PANEL_COUNTS.map((count) => <option key={count} value={count}>{count} 格页面</option>)}
              </select>
            </div>
          </aside>

          <section className="comic-desk">
            {page ? (
              <>
                <div className="comic-page-bar">
                  <div>
                    <strong>{page.title}</strong>
                    <span>
                      {doc.readingDirection === "rtl" ? "右 → 左" : "左 → 右"}
                    </span>
                  </div>
                  <div className="comic-inline-tools">
                    <Button size="sm" icon={<LayoutPanelTop size={14} />} disabled={!!busy}
                      onClick={() => { setTab("layout"); setPreview(false); }}>
                      画面布局
                    </Button>
                    <IconButton
                      label="上一页"
                      disabled={pageIndex <= 0}
                      onClick={() => setPageId(doc.pages[pageIndex - 1].id)}
                    >
                      <ChevronLeft size={15} />
                    </IconButton>
                    <span>
                      {pageIndex + 1} / {doc.pages.length}
                    </span>
                    <IconButton
                      label="下一页"
                      disabled={pageIndex >= doc.pages.length - 1}
                      onClick={() => setPageId(doc.pages[pageIndex + 1].id)}
                    >
                      <ChevronRight size={15} />
                    </IconButton>
                  </div>
                </div>
                <ComicCanvas
                  document={doc}
                  pageId={page.id}
                  selectedId={selectedId}
                  editable={!preview && !busy}
                  editingCorners={tab === "layout" && cornerEdit}
                  onSelect={(id) => {
                    setSelectedId(id);
                    if (tab !== "layout") setTab("panel");
                  }}
                  onRect={rectChange}
                  onTail={(tailX, tailY) => patchBubble({ tailX, tailY })}
                  onCorners={editCorners}
                  onError={reportError}
                />
              </>
            ) : (
              <div className="comic-empty">
                <Button icon={<Plus size={16} />} onClick={() => addPage(3)}>
                  添加第一页
                </Button>
              </div>
            )}
            {page && !preview && (
              <div className="comic-page-actions">
                <Button
                  size="sm"
                  icon={<Wand2 size={14} />}
                  disabled={
                    !!busy || !page.panels.some((p) => !p.selectedRenderId)
                  }
                  onClick={() =>
                    void run("batch", async () => {
                      const value = await ensureSaved();
                      if (!value) return;
                      const jobs = await ipc.comicRenderPage(value.id, page.id);
                      await refresh(value.id);
                      if (!jobs.length) setTab("checks");
                      notify(jobs.length ? `已排队 ${jobs.length} 格` : "本页暂无可入队的缺图分格");
                    })
                  }
                >
                  绘制本页缺图
                </Button>
                <Button
                  size="sm"
                  icon={<Plus size={14} />}
                  onClick={() =>
                    edit((next) => {
                      const target = next.pages.find((p) => p.id === page.id);
                      const panel = newPanel({
                        x: 0.1,
                        y: 0.1,
                        width: 0.4,
                        height: 0.3,
                      });
                      target?.panels.push(panel);
                      setSelectedId(panel.id);
                    })
                  }
                >
                  添加分格
                </Button>
                <Button
                  size="sm"
                  icon={<Wand2 size={14} />}
                  disabled={!!busy}
                  onClick={() => setStoryboardOpen(true)}
                >
                  生成分镜
                </Button>
                <IconButton
                  label="删除当前页"
                  onClick={() => {
                    if (
                      window.confirm("删除当前页及其分镜？画面历史仍会保留。")
                    )
                      edit((next) => {
                        next.pages = next.pages.filter((p) => p.id !== page.id);
                        setPageId(next.pages[0]?.id ?? "");
                        setSelectedId(null);
                      });
                  }}
                >
                  <Trash2 size={14} />
                </IconButton>
              </div>
            )}
          </section>

          <aside className="comic-inspector">
            <div className="comic-tabs">
              {(
                [
                      { key: "panel", label: "分镜", icon: Pencil },
                      { key: "episode", label: "脚本", icon: LayoutPanelTop },
                      { key: "layout", label: "布局", icon: LayoutPanelTop },
                  { key: "cast", label: "角色", icon: Users },
                  { key: "checks", label: "检查", icon: ShieldCheck },
                ] as const
              ).map((item) => (
                <button
                  key={item.key}
                   onClick={() => {
                     setTab(item.key);
                     if (item.key === "layout") setPreview(false);
                   }}
                  className={tab === item.key ? "is-active" : ""}
                >
                  <item.icon size={14} />
                  {item.label}
                  {item.key === "checks" && checks.length > 0 ? (
                    <span>{checks.length}</span>
                  ) : null}
                </button>
              ))}
            </div>
            <div className="comic-inspector-body">
              {tab === "panel" && (
                <>
                  {page && (
                    <div className="comic-panel-picker">
                      {page.panels.map((p, i) => (
                        <button
                          key={p.id}
                          className={panel?.id === p.id ? "is-active" : ""}
                          onClick={() => setSelectedId(p.id)}
                          aria-label={`选择第 ${i + 1} 格`}
                        >
                          {i + 1}
                          {p.selectedRenderId ? <Check size={10} /> : null}
                        </button>
                      ))}
                    </div>
                  )}
                  {!panel ? (
                    <div className="comic-no-selection">
                      {page?.panels.length ? "未选择分格" : "本页没有分格"}
                    </div>
                  ) : (
                    <>
                      <div className="comic-property-heading">
                        <h2>
                          {bubble
                            ? "气泡"
                            : `第 ${(page?.panels.indexOf(panel) ?? 0) + 1} 格`}
                        </h2>
                        <div className="comic-inline-tools">
                          {!bubble && (
                            <>
                              <IconButton
                                label="分格前移"
                                disabled={page?.panels[0]?.id === panel.id}
                                onClick={() =>
                                  edit((next) => {
                                    const list = next.pages.find(
                                      (p) => p.id === page?.id,
                                    )!.panels;
                                    const i = list.findIndex(
                                      (p) => p.id === panel.id,
                                    );
                                    [list[i - 1], list[i]] = [
                                      list[i],
                                      list[i - 1],
                                    ];
                                  })
                                }
                              >
                                <ArrowUp size={14} />
                              </IconButton>
                              <IconButton
                                label="分格后移"
                                disabled={page?.panels.at(-1)?.id === panel.id}
                                onClick={() =>
                                  edit((next) => {
                                    const list = next.pages.find(
                                      (p) => p.id === page?.id,
                                    )!.panels;
                                    const i = list.findIndex(
                                      (p) => p.id === panel.id,
                                    );
                                    [list[i], list[i + 1]] = [
                                      list[i + 1],
                                      list[i],
                                    ];
                                  })
                                }
                              >
                                <ArrowDown size={14} />
                              </IconButton>
                            </>
                          )}
                          <IconButton
                            label={bubble ? "删除气泡" : "删除分格"}
                            onClick={remove}
                          >
                            <Trash2 size={14} />
                          </IconButton>
                        </div>
                      </div>
                      {bubble ? (
                        <>
                          <Field label="文字">
                            <Textarea
                              aria-label="气泡文字"
                              rows={3}
                              value={bubble.text}
                              onChange={(e) =>
                                patchBubble({ text: e.target.value })
                              }
                            />
                          </Field>
                          <div className="comic-form-pair">
                            <Field label="类型">
                              <select
                                className="comic-select"
                                value={bubble.kind}
                                aria-label="气泡类型"
                                onChange={(e) =>
                                  patchBubble({ kind: e.target.value })
                                }
                              >
                                <option value="speech">对白</option>
                                <option value="thought">思考</option>
                                <option value="narration">旁白</option>
                                <option value="sfx">拟声词</option>
                              </select>
                            </Field>
                            <Field label="说话人">
                              <select
                                className="comic-select"
                                value={bubble.speaker}
                                aria-label="说话人"
                                onChange={(e) =>
                                  patchBubble({ speaker: e.target.value })
                                }
                              >
                                <option value="">未指定</option>
                                {doc.cast.map((c) => (
                                  <option key={c.id}>{c.name}</option>
                                ))}
                              </select>
                            </Field>
                          </div>
                          <div className="comic-form-pair">
                            <Field label="字号">
                              <Input
                                type="number"
                                min={12}
                                max={80}
                                aria-label="气泡字号"
                                value={bubble.fontSize}
                                onChange={(e) =>
                                  patchBubble({
                                    fontSize: Number(e.target.value),
                                  })
                                }
                              />
                            </Field>
                            <label className="comic-checkbox">
                              <input
                                type="checkbox"
                                checked={bubble.vertical}
                                onChange={(e) =>
                                  patchBubble({ vertical: e.target.checked })
                                }
                              />
                              竖排
                            </label>
                          </div>
                          <BubbleStylePicker bubble={bubble} disabled={!!busy}
                            onChange={(style) => patchBubble({ style })} />
                          {(bubble.kind === "speech" || (bubble.kind === "thought" && bubble.style === "cloud")) && (
                            <div className="comic-form-pair">
                              <NumberField
                                label="尾巴 X %"
                                value={bubble.tailX * 100}
                                onChange={(n) =>
                                  patchBubble({
                                    tailX: Math.max(0, Math.min(1, n / 100)),
                                  })
                                }
                              />
                              <NumberField
                                label="尾巴 Y %"
                                value={bubble.tailY * 100}
                                onChange={(n) =>
                                  patchBubble({
                                    tailY: Math.max(0, Math.min(1, n / 100)),
                                  })
                                }
                              />
                            </div>
                          )}
                          <Button
                            size="sm"
                            onClick={() => setSelectedId(panel.id)}
                          >
                            返回分格
                          </Button>
                        </>
                      ) : (
                        <>
                          <Field label="叙事目的">
                            <Input
                              aria-label="叙事目的"
                              value={panel.purpose}
                              onChange={(e) =>
                                patchPanel({ purpose: e.target.value })
                              }
                            />
                          </Field>
                          <Field label="景别">
                            <select
                              className="comic-select"
                              value={panel.shot}
                              aria-label="景别"
                              onChange={(e) =>
                                patchPanel({ shot: e.target.value })
                              }
                            >
                              {[
                                ["wide", "远景"],
                                ["medium", "中景"],
                                ["close-up", "特写"],
                                ["overhead", "俯视"],
                                ["low-angle", "仰视"],
                              ].map(([value, label]) => (
                                <option key={value} value={value}>
                                  {label}
                                </option>
                              ))}
                            </select>
                          </Field>
                          <Field label="画面描述">
                            <Textarea
                              aria-label="画面描述"
                              rows={4}
                              value={panel.description}
                              onChange={(e) =>
                                patchPanel({ description: e.target.value })
                              }
                            />
                          </Field>
                          {doc.cast.length > 0 && (
                            <Field label="出场角色">
                              <div className="comic-cast-checks">
                                {doc.cast.map((c) => (
                                  <label key={c.id}>
                                    <input
                                      type="checkbox"
                                      checked={panel.castIds.includes(c.id)}
                                      onChange={(e) =>
                                        patchPanel({
                                          castIds: e.target.checked
                                            ? [...panel.castIds, c.id]
                                            : panel.castIds.filter(
                                                (id) => id !== c.id,
                                              ),
                                        })
                                      }
                                    />
                                    {c.name}
                                  </label>
                                ))}
                              </div>
                            </Field>
                          )}
                          {visualState && panel.castIds.map((castId) => {
                            const name = doc.cast.find((cast) => cast.id === castId)?.name;
                            if (!name) return null;
                            const appearance = visualState.panelLooks.find(
                              (look) => look.panelId === panel.id && look.castId === castId,
                            )?.appearance ?? "";
                            return (
                              <VisualTextForm
                                key={JSON.stringify([panel.id, castId, appearance])}
                                label={`${name}的本格造型`}
                                value={appearance}
                                placeholder="换装、伤痕或随身物"
                                button="保存本格造型"
                                disabled={!!busy}
                                onSave={(appearance) => void updateVisual({ kind: "panelLook", panelId: panel.id, castId, appearance })}
                              />
                            );
                          })}
                          {visualState?.referenceMode && panel.castIds.some((castId) =>
                            visualState.profiles.some((profile) => profile.castId === castId && profile.referenceHash),
                          ) && (
                            <div className="comic-settings-fields">
                              <span className="comic-muted">
                                请核对近景、远景与双人同框中的辨识特征和服装，再确认试画并批量绘制。
                              </span>
                              <Button
                                size="sm"
                                disabled={!!busy || !panel.selectedRenderId}
                                onClick={() => void updateVisual({ kind: "approveTrial", panelId: panel.id })}
                              >
                                确认所选画面的试画
                              </Button>
                            </div>
                          )}
                          <div className="comic-action-row">
                            <Button
                              size="sm"
                              tone="primary"
                              icon={<Wand2 size={14} />}
                              disabled={
                                !!busy ||
                                !panel.description.trim() ||
                                currentRenders.some(
                                  (r) =>
                                    r.status === "running" ||
                                    r.status === "queued",
                                )
                              }
                              onClick={() => void renderPanel()}
                            >
                              绘制这一格
                            </Button>
                            <IconButton
                              label="导入画面"
                              disabled={!!busy}
                              onClick={() => void importArt()}
                            >
                              <ImagePlus size={17} />
                            </IconButton>
                            <IconButton label="添加气泡" onClick={makeBubble}>
                              <MessageCircle size={17} />
                            </IconButton>
                          </div>
                          {panel.selectedRenderId && (
                            <details className="comic-geometry">
                              <summary>画面裁切</summary>
                              <div className="comic-settings-fields">
                                <Field label="缩放">
                                  <input
                                    aria-label="画面缩放"
                                    type="range"
                                    min={1}
                                    max={4}
                                    step={0.05}
                                    value={panel.zoom ?? 1}
                                    onChange={(e) =>
                                      patchPanel({
                                        zoom: Number(e.target.value),
                                      })
                                    }
                                  />
                                </Field>
                                <Field label="水平取景">
                                  <input
                                    aria-label="水平取景"
                                    type="range"
                                    min={0}
                                    max={1}
                                    step={0.01}
                                    value={panel.cropX ?? 0.5}
                                    onChange={(e) =>
                                      patchPanel({
                                        cropX: Number(e.target.value),
                                      })
                                    }
                                  />
                                </Field>
                                <Field label="垂直取景">
                                  <input
                                    aria-label="垂直取景"
                                    type="range"
                                    min={0}
                                    max={1}
                                    step={0.01}
                                    value={panel.cropY ?? 0.5}
                                    onChange={(e) =>
                                      patchPanel({
                                        cropY: Number(e.target.value),
                                      })
                                    }
                                  />
                                </Field>
                              </div>
                            </details>
                          )}
                          <div className="comic-bubble-list">
                            {panel.bubbles.map((b, i) => (
                              <button
                                key={b.id}
                                onClick={() => setSelectedId(b.id)}
                              >
                                <MessageCircle size={12} />
                                <span>{b.text || `气泡 ${i + 1}`}</span>
                              </button>
                            ))}
                          </div>
                        </>
                      )}
                      {object && (
                        <details className="comic-geometry" open>
                          <summary>位置与尺寸</summary>
                          <div className="comic-form-pair">
                            {(
                              [
                                ["x", "X %"],
                                ["y", "Y %"],
                                ["width", "宽 %"],
                                ["height", "高 %"],
                              ] as const
                            ).map(([key, label]) => (
                              <NumberField
                                key={key}
                                label={label}
                                value={object.rect[key] * 100}
                                onChange={(value) => {
                                  const rect = {
                                    ...object.rect,
                                    [key]: value / 100,
                                  };
                                  rect.width = Math.max(
                                    0.02,
                                    Math.min(1, rect.width),
                                  );
                                  rect.height = Math.max(
                                    0.02,
                                    Math.min(1, rect.height),
                                  );
                                  rect.x = Math.max(
                                    0,
                                    Math.min(1 - rect.width, rect.x),
                                  );
                                  rect.y = Math.max(
                                    0,
                                    Math.min(1 - rect.height, rect.y),
                                  );
                                  rectChange(object.id, rect);
                                }}
                              />
                            ))}
                          </div>
                        </details>
                      )}
                      {!bubble && (
                        <section className="comic-versions">
                          <h3>
                            画面版本 <span>{currentRenders.length}</span>
                          </h3>
                          {currentRenders.map((render) => (
                            <RenderVersion
                              key={render.id}
                              render={render}
                              selected={panel.selectedRenderId === render.id}
                              disabled={!!busy}
                              onSelect={() => void acceptArt(render)}
                              onCancel={() =>
                                void run("cancel", async () => {
                                  await ipc.comicCancel(render.id);
                                  await refresh(doc.id);
                                })
                              }
                              onReject={() =>
                                void run("reject", async () => {
                                  if (render.candidateId)
                                    await ipc.candidateReject(
                                      render.candidateId,
                                    );
                                  await refresh(doc.id);
                                })
                              }
                            />
                          ))}
                        </section>
                      )}
                    </>
                  )}
                </>
              )}
              {tab === "episode" && (
                <>
                  <Field label="话标题">
                    <Input
                      aria-label="话标题"
                      value={doc.title}
                      onChange={(e) =>
                        edit((next) => {
                          next.title = e.target.value;
                        })
                      }
                    />
                  </Field>
                  {sources && <ChapterSourceSelect
                    chapters={sources.chapters}
                    value={doc.outlineId ?? ""}
                    onChange={(chapter) => edit((next) => {
                      next.outlineId = chapter?.id;
                      if (chapter && !next.script.trim()) next.script = chapter.script;
                    })}
                  />}
                  {linkedChapter && <details className="comic-source-box">
                    <summary>查看章纲 · {linkedChapter.label}</summary>
                    <p className="comic-source-script">{linkedChapter.script || "章纲暂无情节内容。"}</p>
                    <p className="comic-muted">生成分镜时会读取当前章纲；下方本话脚本可单独编辑。</p>
                  </details>}
                  <Field label="本话脚本">
                    <Textarea
                      aria-label="本话脚本"
                      rows={8}
                      value={doc.script}
                      onChange={(e) =>
                        edit((next) => {
                          next.script = e.target.value;
                        })
                      }
                    />
                  </Field>
                  <EpisodeReferences
                    options={sources?.references ?? []}
                    selected={doc.references ?? []}
                    onChange={(references) => edit((next) => { next.references = references; })}
                  />
                  {sourcesError && <p className="comic-muted" role="status">无法载入项目资料：{sourcesError}</p>}
                  <Field label="画风">
                    <Textarea
                      aria-label="漫画画风"
                      rows={3}
                      value={doc.style}
                      onChange={(e) =>
                        edit((next) => {
                          next.style = e.target.value;
                        })
                      }
                    />
                  </Field>
                  <Field label="阅读方向">
                    <select
                      className="comic-select"
                      value={doc.readingDirection}
                      aria-label="阅读方向"
                      onChange={(e) =>
                        edit((next) => {
                          next.readingDirection = e.target.value;
                        })
                      }
                    >
                      <option value="rtl">从右向左</option>
                      <option value="ltr">从左向右</option>
                    </select>
                  </Field>
                  {page && (
                    <>
                      <Field label="当前页标题">
                        <Input
                          value={page.title}
                          aria-label="当前页标题"
                          onChange={(e) =>
                            edit((next) => {
                              next.pages.find((p) => p.id === page.id)!.title =
                                e.target.value;
                            })
                          }
                        />
                      </Field>
                      <Field label="翻页悬念">
                        <Textarea
                          rows={2}
                          value={page.hook}
                          aria-label="翻页悬念"
                          onChange={(e) =>
                            edit((next) => {
                              next.pages.find((p) => p.id === page.id)!.hook =
                                e.target.value;
                            })
                          }
                        />
                      </Field>
                    </>
                  )}
                  <Button
                    size="sm"
                    icon={<Wand2 size={14} />}
                    disabled={!!busy}
                    onClick={() => setStoryboardOpen(true)}
                  >
                    生成分页分镜
                  </Button>
                  {hasBatchCandidates && (
                    <div className="comic-settings-fields">
                      <Button size="sm" tone="primary" disabled={!!busy || selectedCandidates.length < 2}
                        onClick={() => void acceptStoryboards(selectedCandidates)}>
                        确认所选分镜{selectedCandidates.length ? `（${selectedCandidates.length} 份）` : ""}
                      </Button>
                      <p className="comic-muted">勾选要确认的候选。新增页按勾选顺序追加，同一页发生冲突时会保留未通过的候选。</p>
                    </div>
                  )}
                  {candidates.map((candidate) => {
                    const targetId = candidate.payload.storyboardPage?.pageId;
                    const appendIds = appendedPageIds(candidate);
                    const scoped = scopedStoryboard(candidate);
                    const selection = selectedCandidates.findIndex((item) => item.id === candidate.id);
                    const version = Math.max(doc.revision, latest?.revision ?? 0);
                    const stale = !scoped && typeof candidate.payload.revision === "number" && candidate.payload.revision !== version;
                    const candidatePages: Page[] = Array.isArray(candidate.payload.pages)
                      ? candidate.payload.pages.filter((p: Page) => appendIds.length ? appendIds.includes(p.id) : !targetId || p.id === targetId) : [];
                    return (
                    <div key={candidate.id} className="comic-candidate">
                      <h3>{appendIds.length ? "追加页候选" : "分镜候选"}</h3>
                      <span>
                        {candidatePages.length} 页 · {stale ? "基于旧版本" : "待确认"}
                      </span>
                      {scoped && hasBatchCandidates && (
                        <label className="comic-checkbox">
                          <input type="checkbox" checked={selection >= 0} disabled={!!busy}
                            onChange={(event) => {
                              const checked = event.target.checked;
                              setCandidateOrder((order) => checked ? [...order.filter((id) => id !== candidate.id), candidate.id]
                                : order.filter((id) => id !== candidate.id));
                            }} />
                          {`勾选 ${candidatePages[0]?.title || "分镜"}${selection >= 0 ? `（第 ${selection + 1} 项）` : ""}`}
                        </label>
                      )}
                      {stale && <p className="comic-muted">仍可查看原分镜，请基于当前页稿重新生成后再确认。</p>}
                      <details>
                        <summary>查看分镜</summary>
                        <div className="comic-candidate-pages">
                          {candidatePages.map(
                              (p: Page, index: number) => (
                                <section key={p.id || index}>
                                  <h4>
                                    {scoped ? p.title : `第 ${index + 1} 页 · ${p.title}`}
                                  </h4>
                                  {Array.isArray(p.panels) &&
                                    p.panels.map(
                                      (panel: ComicPanel, number: number) => (
                                        <div key={panel.id || number}>
                                          <strong>
                                            第 {number + 1} 格
                                            {panel.purpose
                                              ? ` · ${panel.purpose}`
                                              : ""}
                                          </strong>
                                          <p>{panel.description}</p>
                                          {Array.isArray(panel.bubbles) &&
                                            panel.bubbles.map(
                                              (
                                                bubble: ComicBubble,
                                                b: number,
                                              ) => (
                                                <p key={bubble.id || b}>
                                                  {bubble.speaker
                                                    ? `${bubble.speaker}：`
                                                    : ""}
                                                  {bubble.text}
                                                </p>
                                              ),
                                            )}
                                        </div>
                                      ),
                                    )}
                                  {p.hook && (
                                    <p className="comic-muted">
                                      翻页：{p.hook}
                                    </p>
                                  )}
                                </section>
                              ),
                            )}
                        </div>
                      </details>
                      <div className="comic-action-row">
                        <Button
                          size="sm"
                          icon={<Check size={13} />}
                          disabled={!!busy || stale}
                          onClick={() => void acceptStoryboards([candidate])}
                        >
                          确认分镜
                        </Button>
                        <Button
                          size="sm"
                          disabled={!!busy}
                          onClick={() =>
                            void run("reject", async () => {
                              await ipc.candidateReject(candidate.id);
                              await refresh(doc.id);
                            })
                          }
                        >
                          拒绝
                        </Button>
                      </div>
                    </div>
                    );
                  })}
                </>
              )}
              {tab === "layout" && (page ? (
                <LayoutControls key={page.id} page={page} rtl={doc.readingDirection === "rtl"} bubble={bubble} disabled={!!busy}
                  editingCorners={cornerEdit} panel={panel} onToggleCorners={toggleCornerEdit}
                  onResetCorners={() => patchPanel({ shape: undefined, corners: undefined })}
                  onApply={applyLayout} onSelect={setSelectedId} onStyle={(style) => patchBubble({ style })} onConfirm={confirmLayout} />
              ) : <p className="comic-muted">生成分镜或添加页面后，即可设置画面布局。</p>)}
              {tab === "cast" && (
                <>
                  <div className="comic-property-heading">
                    <h2>角色视觉档案</h2>
                    <IconButton
                      label="添加角色"
                      onClick={() =>
                        edit((next) => {
                          next.cast.push({
                            id: uid(),
                            name: "新角色",
                            appearance: "",
                            outfit: "",
                          });
                        })
                      }
                    >
                      <Plus size={16} />
                    </IconButton>
                  </div>
                  {visualState && (
                    <Field label="参考图生图">
                      <label className="comic-source-row">
                        <input
                          type="checkbox"
                          checked={visualState.referenceMode}
                          disabled={!!busy}
                          onChange={(e) => void updateVisual({ kind: "mode", enabled: e.target.checked })}
                        />
                        <span>为当前分支启用参考图</span>
                      </label>
                      <span className="comic-muted">启用后，绘制时会按生图设置中的「参考图协议」，将本格出场角色的参考图发送给已配置的生图服务。</span>
                    </Field>
                  )}
                  <Field label="从项目人物添加">
                    <select
                      aria-label="从项目人物添加"
                      className="comic-select"
                      value=""
                      disabled={!sources?.characters.some((person) => !doc.cast.some((profile) => profile.sourceCharacterId === person.id))}
                      onChange={(e) => importProjectCharacter(e.target.value)}
                    >
                      <option value="">{sources?.characters.length ? "选择人物" : "暂无已确认的项目人物"}</option>
                      {sources?.characters.filter((person) => !doc.cast.some((profile) => profile.sourceCharacterId === person.id))
                        .map((person) => <option key={person.id} value={person.id}>{person.canonicalName}</option>)}
                    </select>
                    <span className="comic-muted">关联唯一同名档案，或添加新档案。新档案可沿用其他话的固定外貌，本话服装单独填写。</span>
                  </Field>
                  {doc.cast.map((character) => (
                    <CastEditor
                      key={character.id}
                      character={character}
                      visual={visualState?.profiles.find((profile) => profile.castId === character.id)}
                      visualReady={!!visualState}
                      trialStatus={visualState?.referenceMode && visualState.profiles.some((profile) =>
                        profile.castId === character.id && profile.referenceHash,
                      ) ? (visualState.approvedTrials.includes(character.id) ? "本话试画已确认" : "本话待确认试画") : undefined}
                      busy={!!busy}
                      onSaveAppearance={(appearance) => void updateVisual({ kind: "profile", castId: character.id, appearance })}
                      onImportReference={() => void importReference(character.id)}
                      onClearReference={() => {
                        if (window.confirm(`移除“${character.name}”的参考图？`))
                          void updateVisual({ kind: "clearReference", castId: character.id });
                      }}
                      onUseSelected={panel?.selectedRenderId && panel.castIds.length === 1 && panel.castIds[0] === character.id
                        ? () => void updateVisual({ kind: "useSelectedReference", castId: character.id, panelId: panel.id })
                        : undefined}
                      loadReference={() => ipc.comicVisualReference(doc.id, character.id)}
                      onError={reportError}
                      sourceName={character.sourceCharacterId ? sources?.characters.find((person) => person.id === character.sourceCharacterId)?.canonicalName : undefined}
                      onUnlink={() => edit((next) => {
                        const profile = next.cast.find((item) => item.id === character.id);
                        if (profile) delete profile.sourceCharacterId;
                      })}
                      onChange={(patch) =>
                        edit((next) => {
                          Object.assign(
                            next.cast.find((c) => c.id === character.id)!,
                            patch,
                          );
                        })
                      }
                      onDelete={() => {
                        if (
                          window.confirm(`删除“${character.name}”的视觉档案？`)
                        )
                          edit((next) => {
                            next.cast = next.cast.filter(
                              (c) => c.id !== character.id,
                            );
                            next.pages.forEach((p) =>
                              p.panels.forEach((panel) => {
                                panel.castIds = panel.castIds.filter(
                                  (id) => id !== character.id,
                                );
                              }),
                            );
                          });
                      }}
                    />
                  ))}
                </>
              )}
              {tab === "checks" && (
                <>
                  <div className="comic-property-heading">
                    <h2>成页检查</h2>
                    <IconButton
                      label="重新检查"
                      disabled={!!busy}
                      onClick={() =>
                        void run("checks", async () => {
                          const value = await ensureSaved();
                          if (value) await refresh(value.id);
                        })
                      }
                    >
                      <RefreshCw size={14} />
                    </IconButton>
                  </div>
                  {dirty && <div className="comic-muted">保存修改并重新检查后可勾选分格。</div>}
                  {queue?.episodeId === doc.id && (
                    <DrawingQueue
                      key={doc.id}
                      items={queue.items}
                      disabled={dirty || !!busy}
                      onOpenPanel={openPanel}
                      onQueue={(selections) => run("queue", async () => {
                        try {
                          const jobs = await ipc.comicQueueSelected(doc.id, selections);
                          notify(`已排队 ${jobs.length} 格`);
                        } finally {
                          await refresh(doc.id);
                        }
                      })}
                    />
                  )}
                  {checks.length === 0 ? (
                    <div className="comic-check-pass">
                      <Check size={19} />
                      当前已保存版本未发现成页问题
                    </div>
                  ) : (
                    checks.map((check, i) => (
                      <button
                        key={i}
                        className={`comic-check ${check.severity}`}
                        onClick={() => openPanel(check.pageId, check.panelId)}
                      >
                        <strong>
                          {check.severity === "error" ? "待处理" : "留意"}
                        </strong>
                        <span>{check.message}</span>
                      </button>
                    ))
                  )}
                </>
              )}
            </div>
          </aside>
        </div>
      )}

      <Modal
        open={newOpen}
        onOpenChange={setNewOpen}
        title="新建漫画话"
        footer={
          <Button
            tone="primary"
            icon={<Plus size={14} />}
            disabled={!!busy || !newTitle.trim()}
            onClick={() =>
              void run("create", async () => {
                if (dirty && !window.confirm("放弃当前未保存修改并新建？"))
                  return;
                const next = blank();
                next.title = newTitle;
                if (newOutlineId) {
                  const chapter = sources?.chapters.find((item) => item.id === newOutlineId);
                  if (!chapter) throw new Error("所选章纲已不可用");
                  next.outlineId = chapter.id;
                  next.script = chapter.script;
                }
                const value = await ipc.comicSave(next);
                await refresh(value.id);
                install(value);
                setSelectedId(value.pages[0]?.panels[0]?.id ?? null);
                setNewOpen(false);
                setTab("episode");
              })
            }
          >
            创建
          </Button>
        }
      >
        {sources && <ChapterSourceSelect chapters={sources.chapters} value={newOutlineId} onChange={(chapter) => {
          setNewOutlineId(chapter?.id ?? "");
          if (chapter) setNewTitle(chapter.title);
        }} />}
        <Field label="话标题">
          <Input
            aria-label="新话标题"
            value={newTitle}
            onChange={(e) => setNewTitle(e.target.value)}
          />
        </Field>
      </Modal>
      <Modal
        open={storyboardOpen}
        onOpenChange={setStoryboardOpen}
        title="生成分页分镜"
        footer={
          <Button
            tone="primary"
            icon={<Wand2 size={14} />}
            disabled={!!busy || !doc || !Number.isInteger(pageCount) || pageCount < 1 || pageCount > 12}
            onClick={() =>
              void run("storyboard", async () => {
                const value = await ensureSaved();
                if (!value) return;
                setStoryboardOpen(false);
                await ipc.comicStoryboard(value.id, pageCount, instruction, value.outlineId ? finishEpisode : null);
                await refresh(value.id);
                setTab("episode");
                await useAppStore.getState().refreshProject();
                notify(`已生成 ${pageCount} 页分镜候选`);
              })
            }
          >
            生成候选
          </Button>
        }
      >
        <div className="comic-settings-fields">
          <div className="comic-action-row">
            <Button size="sm" onClick={() => setPageCount(10)}>追加 10 页</Button>
          </div>
          <Field label="本批追加页数">
            <Input
              aria-label="本批追加页数"
              type="number"
              min={1}
              max={12}
              value={pageCount}
              onChange={(e) => setPageCount(Number(e.target.value))}
            />
          </Field>
          {pageCount > 4 && (
            <p className="comic-muted">先规划整批的剧情节拍，再分段续写。全部完成后提交一份分镜候选。</p>
          )}
          <Field label="本批要求">
            <Textarea
              aria-label="本批要求"
              rows={4}
              value={instruction}
              onChange={(e) => setInstruction(e.target.value)}
            />
          </Field>
          {doc?.outlineId && <label className="comic-source-toggle">
            <input type="checkbox" checked={finishEpisode} onChange={(event) => setFinishEpisode(event.target.checked)} />
            本批写到话末（使用章末钩子）
          </label>}
        </div>
      </Modal>
      <Modal open={settings} onOpenChange={setSettings} title="生图模型">
        <ImageSettings
          onSaved={() => {
            notify("生图配置已保存");
            setSettings(false);
          }}
        />
      </Modal>
    </div>
  );
}

function IconButton({
  label,
  active,
  children,
  ...props
}: {
  label: string;
  active?: boolean;
  children: ReactNode;
} & React.ButtonHTMLAttributes<HTMLButtonElement>) {
  return (
    <button
      type="button"
      title={label}
      aria-label={label}
      className={`comic-icon-button ${active ? "is-active" : ""}`}
      {...props}
    >
      {children}
    </button>
  );
}
function NumberField({
  label,
  value,
  onChange,
}: {
  label: string;
  value: number;
  onChange: (value: number) => void;
}) {
  return (
    <Field label={label}>
      <Input
        aria-label={label}
        type="number"
        step="0.5"
        value={Number(value.toFixed(2))}
        onChange={(e) => {
          if (e.target.value !== "" && Number.isFinite(Number(e.target.value)))
            onChange(Number(e.target.value));
        }}
      />
    </Field>
  );
}
function VisualTextForm({
  label, value, placeholder, button, disabled, onSave,
}: {
  label: string;
  value: string;
  placeholder?: string;
  button: string;
  disabled: boolean;
  onSave: (value: string) => void;
}) {
  const [text, setText] = useState(value);
  return (
    <div className="comic-settings-fields">
      <Field label={label}>
        <Textarea aria-label={label} rows={2} value={text} placeholder={placeholder}
          onChange={(event) => setText(event.target.value)} />
      </Field>
      <Button size="sm" disabled={disabled || text.trim() === value} onClick={() => onSave(text)}>
        {button}
      </Button>
    </div>
  );
}

function CastEditor({
  character,
  sourceName,
  visual,
  visualReady,
  trialStatus,
  busy,
  onSaveAppearance,
  onImportReference,
  onClearReference,
  onUseSelected,
  loadReference,
  onError,
  onUnlink,
  onChange,
  onDelete,
}: {
  character: ComicCast;
  sourceName?: string;
  visual?: ComicVisualState["profiles"][number];
  visualReady: boolean;
  trialStatus?: string;
  busy: boolean;
  onSaveAppearance: (appearance: string) => void;
  onImportReference: () => void;
  onClearReference: () => void;
  onUseSelected?: () => void;
  loadReference: () => Promise<string>;
  onError: (error: string) => void;
  onUnlink: () => void;
  onChange: (patch: Partial<ComicCast>) => void;
  onDelete: () => void;
}) {
  const [referencePreview, setReferencePreview] = useState<{ hash: string; url: string } | null>(null);
  const referenceHash = visual?.referenceHash;
  return (
    <section className="comic-cast-editor">
      <div className="comic-property-heading">
        <Input
          aria-label="角色姓名"
          value={character.name}
          onChange={(e) => onChange({ name: e.target.value })}
        />
        <IconButton label={`删除角色 ${character.name}`} onClick={onDelete}>
          <Trash2 size={14} />
        </IconButton>
      </div>
      {character.sourceCharacterId && <div className="comic-source-row">
        <span>{sourceName ? `关联项目人物：${sourceName}` : "原关联人物不可用"}</span>
        <button type="button" onClick={onUnlink}>解除关联</button>
      </div>}
      {visual ? (
        <VisualTextForm
          key={visual.appearance}
          label={`${character.name}的外貌`}
          value={visual.appearance}
          button="保存确认外貌"
          disabled={busy}
          onSave={onSaveAppearance}
        />
      ) : (
        <Field label="固定外貌">
          <Textarea
            aria-label={`${character.name}的外貌`}
            rows={3}
            value={character.appearance}
            onChange={(e) => onChange({ appearance: e.target.value })}
          />
          {visualReady && <Button size="sm" disabled={busy || !character.appearance.trim()}
            onClick={() => onSaveAppearance(character.appearance)}>
            确认角色外貌
          </Button>}
        </Field>
      )}
      {visualReady && (
        <div className="comic-settings-fields">
          <div className="comic-muted">
            {character.sourceCharacterId ? "确认的固定外貌和参考图按项目人物跨话复用。" : "关联项目人物后可创建跨话复用的视觉档案。"}
            {trialStatus && ` ${trialStatus}。`}
          </div>
          <div className="comic-action-row">
            <Button size="sm" disabled={busy} onClick={onImportReference}>导入并确认参考图</Button>
            {onUseSelected && <Button size="sm" disabled={busy} onClick={onUseSelected}>将当前选稿设为参考图</Button>}
            {referenceHash && <>
              <Button size="sm" disabled={busy} onClick={() => {
                if (referencePreview?.hash === referenceHash) {
                  setReferencePreview(null);
                } else {
                  void loadReference().then(
                    (url) => setReferencePreview({ hash: referenceHash, url }),
                    (error: unknown) => onError(message(error)),
                  );
                }
              }}>{referencePreview?.hash === referenceHash ? "收起参考图" : "查看参考图"}</Button>
              <Button size="sm" disabled={busy} onClick={onClearReference}>移除参考图</Button>
            </>}
          </div>
          {referencePreview && referencePreview.hash === referenceHash && (
            <img style={{ maxWidth: "100%", maxHeight: 240, objectFit: "contain" }}
              src={referencePreview.url} alt={`${character.name}的参考图`} />
          )}
        </div>
      )}
      <Field label="本话服装">
        <Textarea
          rows={2}
          value={character.outfit}
          onChange={(e) => onChange({ outfit: e.target.value })}
        />
      </Field>
    </section>
  );
}
function RenderVersion({
  render,
  selected,
  disabled,
  onSelect,
  onCancel,
  onReject,
}: {
  render: ComicRender;
  selected: boolean;
  disabled: boolean;
  onSelect: () => void;
  onCancel: () => void;
  onReject: () => void;
}) {
  const [src, setSrc] = useState("");
  const [error, setError] = useState("");
  useEffect(() => {
    let active = true;
    if (render.status === "ready")
      void ipc
        .comicAsset(render.id)
        .then((value) => {
          if (active) setSrc(value);
        })
        .catch((e: unknown) => {
          if (active) setError(message(e));
        });
    return () => {
      active = false;
    };
  }, [render.id, render.status]);
  const statuses: Record<string, string> = {
    running: "绘制中",
    queued: "排队中",
    ready: "待选稿",
    failed: "失败",
    cancelled: "已取消",
    interrupted: "已中断",
  };
  const status = statuses[render.status] ?? render.status;
  return (
    <article className={`comic-render ${selected ? "is-selected" : ""}`}>
      {src && (
        <a
          href={src}
          target="_blank"
          rel="noreferrer"
          aria-label="查看画面原图"
        >
          <img src={src} alt="画面候选" />
        </a>
      )}
      <div className="comic-render-meta">
        <span>
          {selected
            ? "已选用"
            : render.reviewStatus === "rejected"
              ? "已拒绝"
              : status}
        </span>
        <time>
          {new Date(render.createdAt).toLocaleTimeString([], {
            hour: "2-digit",
            minute: "2-digit",
          })}
        </time>
      </div>
      {(render.error || error) && <p role="alert">{render.error || error}</p>}
      {["running", "queued"].includes(render.status) ? (
        <Button
          size="sm"
          icon={<Square size={12} />}
          disabled={disabled}
          onClick={onCancel}
        >
          取消
        </Button>
      ) : render.status === "ready" &&
        !selected &&
        render.reviewStatus !== "rejected" ? (
        <div className="comic-action-row">
          <Button
            size="sm"
            icon={<Check size={12} />}
            disabled={disabled}
            onClick={onSelect}
          >
            {render.reviewStatus === "accepted" || !render.candidateId ? "选用此版" : "确认选用"}
          </Button>
          {render.reviewStatus === "pending" && (
            <IconButton label="拒绝画面" disabled={disabled} onClick={onReject}>
              <X size={14} />
            </IconButton>
          )}
        </div>
      ) : null}
    </article>
  );
}

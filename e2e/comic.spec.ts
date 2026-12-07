import { expect, test, type Page } from "@playwright/test";

async function mockComic(page: Page, hasProject = true) {
  await page.addInitScript((hasProject: boolean) => {
    const rect = { x: 0.05, y: 0.05, width: 0.43, height: 0.42 };
    const panel = (id: string, x: number) => ({
      id,
      purpose: "建立雨夜的悬念",
      shot: "wide",
      description: "雨夜，一名邮差站在车站灯下，手中握着未署名的信。",
      castIds: ["lin"],
      rect: { ...rect, x },
      bubbles: [],
      selectedRenderId: null,
    });
    let document: any = {
      id: "episode",
      title: "第一话 · 雨夜来信",
      script: "邮差在末班车离站前收到一封来自明天的信。",
      style: "黑白漫画，清晰墨线和网点",
      readingDirection: "rtl",
      cast: [
        {
          id: "lin",
          name: "林澈",
          appearance: "黑色短发，左眉一道浅疤，清瘦青年",
          outfit: "浅色邮差制服，斜挎邮包",
        },
      ],
      pages: [
        {
          id: "page1",
          title: "雨中的车站",
          hook: "信封上的日期是明天",
          panels: [panel("panel1", 0.52), panel("panel2", 0.05)],
        },
      ],
      revision: 1,
      updatedAt: "2026-11-13T08:00:00Z",
    };
    const jobs: any[] = [];
    let storyboardCandidate: any = null;
    const appendCandidates: any[] = [];
    const visual = {
      referenceMode: false,
      profiles: [] as { castId: string; appearance: string; referenceHash: string | null }[],
      panelLooks: [] as { panelId: string; castId: string; appearance: string }[],
      approvedTrials: [] as string[],
    };
    let config = {
      baseUrl: "https://images.example/v1",
      model: "qwen-image-3.0-pro",
      supportedSizes: [],
      hasApiKey: true,
    };
    let callbacks = 0;
    const clone = (value: any) => JSON.parse(JSON.stringify(value));
    let textConfig: any = {
      baseUrl: "https://text.example/v1",
      model: "text",
      temperature: 0.8,
      maxTokens: 4096,
      embeddingMode: "off",
      embeddingModel: null,
      embeddingBaseUrl: null,
      embeddingDimensions: null,
      embeddingBatchSize: 32,
      embeddingAutoIndex: false,
      hasApiKey: true,
    };
    let embeddingCredentials = { useTextKey: true, hasApiKey: false };
    const state = {
      selected: false,
      exported: "",
      savedConfig: null as any,
      savedTextConfig: null as any,
      savedEmbeddingCredentials: null as any,
      textKey: "stored-text-fixture",
      imageKey: "stored-image-fixture",
      embeddingKey: "",
      textTestCalls: 0,
      imageTestCalls: 0,
      embeddingTestCalls: 0,
      failTextSave: false,
      failImageSave: false,
      failEmbeddingSave: false,
      savedEpisode: null as any,
      acceptedStoryboardPages: [] as string[],
      seedPendingAppends: () => {
        for (const [id, title] of [["door", "打开车厢门"], ["arrival", "列车靠站"]]) {
          appendCandidates.push({ id, payload: { ...clone(document),
            storyboardAppend: { pageIds: [id] },
            pages: [...clone(document.pages), { id, title, hook: "", panels: [panel(`${id}-panel`, 0.52)] }],
          } });
        }
      },
      updateSavedPanel: (index: number, description: string) => {
        document.pages[0].panels[index].description = description;
        document.revision++;
      },
      storyboardRequest: null as any,
      queueItems: [] as any[],
      queuedSelections: [] as any[],
    };
    (window as any).__comicState = state;
    const canvas = window.document.createElement("canvas");
    canvas.width = 256;
    canvas.height = 320;
    const ctx = canvas.getContext("2d")!;
    ctx.fillStyle = "#f2f2f2";
    ctx.fillRect(0, 0, 256, 320);
    ctx.fillStyle = "#181818";
    ctx.fillRect(0, 250, 256, 70);
    ctx.fillRect(190, 30, 8, 250);
    ctx.fillRect(170, 25, 48, 9);
    ctx.strokeStyle = "#999";
    ctx.lineWidth = 1;
    for (let x = 0; x < 280; x += 14) {
      ctx.beginPath();
      ctx.moveTo(x, 0);
      ctx.lineTo(x - 60, 230);
      ctx.stroke();
    }
    ctx.fillStyle = "#fff";
    ctx.beginPath();
    ctx.arc(120, 115, 24, 0, Math.PI * 2);
    ctx.fill();
    ctx.strokeStyle = "#111";
    ctx.lineWidth = 4;
    ctx.stroke();
    ctx.fillStyle = "#222";
    ctx.beginPath();
    ctx.arc(120, 106, 25, Math.PI, 0);
    ctx.fill();
    ctx.fillRect(98, 140, 45, 75);
    ctx.fillRect(101, 210, 14, 48);
    ctx.fillRect(130, 210, 14, 48);
    ctx.fillStyle = "#fff";
    ctx.fillRect(136, 160, 32, 22);
    ctx.strokeRect(136, 160, 32, 22);
    const artwork = canvas.toDataURL("image/png");
    const preview = (doc: any, pageId: string) => {
      const p = doc.pages.find((p: any) => p.id === pageId);
      return `<svg xmlns="http://www.w3.org/2000/svg" width="1200" height="1700"><rect width="1200" height="1700" fill="white"/>${p.panels
        .map((panel: any, i: number) => {
          const r = panel.rect;
          const x = r.x * 1200,
            y = r.y * 1700,
            w = r.width * 1200,
            h = r.height * 1700;
          return `<rect x="${x}" y="${y}" width="${w}" height="${h}" fill="#edf0f2" stroke="black" stroke-width="4"/>${panel.selectedRenderId ? `<image href="${artwork}" x="${x}" y="${y}" width="${w}" height="${h}" preserveAspectRatio="xMidYMid meet"/>` : `<text x="${x + 25}" y="${y + 50}" font-size="35">${i + 1}</text>`}${panel.bubbles.map((b: any) => `<rect x="${b.rect.x * 1200}" y="${b.rect.y * 1700}" width="${b.rect.width * 1200}" height="${b.rect.height * 1700}" fill="white" stroke="black"/><text x="${b.rect.x * 1200 + 15}" y="${b.rect.y * 1700 + 35}" font-size="${b.fontSize}">${b.text.replace(/&/g, "&amp;").replace(/</g, "&lt;")}</text>`).join("")}`;
        })
        .join("")}</svg>`;
    };
    (window as any).__TAURI_INTERNALS__ = {
      transformCallback: (callback: any) => {
        const id = ++callbacks;
        (window as any)[`_${id}`] = callback;
        return id;
      },
      unregisterCallback: () => {},
      invoke: async (command: string, args: any = {}) => {
        switch (command) {
          case "model_get":
            return clone(textConfig);
          case "model_save": {
            if (state.failTextSave) throw new Error("文本配置保存失败");
            state.savedTextConfig = clone(args.input);
            const { apiKey, ...values } = args.input;
            if (apiKey) state.textKey = apiKey;
            textConfig = {
              ...textConfig,
              ...values,
              hasApiKey: !!state.textKey,
            };
            return clone(textConfig);
          }
          case "model_test":
            state.textTestCalls++;
            return {
              ok: true,
              message: "文本连接成功",
              model: textConfig.model,
              latencyMs: 10,
            };
          case "embedding_credentials_get":
            return clone(embeddingCredentials);
          case "embedding_credentials_save":
            if (state.failEmbeddingSave) throw new Error("检索密钥保存失败");
            state.savedEmbeddingCredentials = clone(args);
            if (args.apiKey) state.embeddingKey = args.apiKey;
            embeddingCredentials = {
              useTextKey: args.useTextKey,
              hasApiKey: !!state.embeddingKey,
            };
            return clone(embeddingCredentials);
          case "embedding_status":
            return { ready: 0, stale: 0, error: 0, otherModel: 0 };
          case "embedding_test":
            state.embeddingTestCalls++;
            return {
              ok: true,
              message: "检索连接成功",
              model: "embed",
              latencyMs: 10,
            };
          case "project_state":
            if (!hasProject) return null;
            return {
              project: {
                id: "comic",
                name: "雨夜来信",
                rootPath: "/stories/rain",
                mode: "idea",
                activeBranchId: "main",
                writingLanguage: "zh-CN",
                schemaVersion: 12,
                createdAt: "now",
                updatedAt: "now",
              },
              counts: {
                premises: 1,
                sessions: 0,
                pendingCandidates: jobs.filter(
                  (j) => j.reviewStatus === "pending",
                ).length,
                chapters: 0,
                entities: 1,
                knowledgeEntries: 0,
                openIssues: 0,
                promises: 0,
              },
            };
          case "branch_list":
            return [
              {
                id: "main",
                name: "主线",
                parentBranchId: null,
                status: "active",
                createdAt: "now",
                isCurrent: true,
              },
            ];
          case "workflow_pipeline":
            return { stages: [], activeKey: "comic_storyboard" };
          case "craft_report":
            return {
              chapterCount: 0,
              chaptersWithShift: 0,
              chaptersWithHook: 0,
              openThreads: 0,
              checks: [],
            };
          case "comic_episodes":
            return [clone(document)];
          case "comic_project_sources":
            return {
              chapters: [{ id: "chapter-1", label: "第 1 章 · 未来的信", title: "未来的信", script: "核心冲突：信来自明天\n章末钩子：空轨上亮起车灯" }],
              characters: [{ id: "project-lin", canonicalName: "林澈" }],
              references: [{ reference: { kind: "knowledge", id: "ticket" }, title: "湿车票", summary: "票角焦黑" }],
            };
          case "comic_episode_save":
            if (args.input.id && args.input.revision !== document.revision) {
              throw new Error("这一话已被其他操作修改，请重新载入后再保存");
            }
            document = {
              ...clone(args.input),
              id: args.input.id || "new",
              revision: document.revision + 1,
            };
            state.savedEpisode = clone(document);
            return clone(document);
          case "comic_storyboard_generate":
            state.storyboardRequest = clone(args);
            storyboardCandidate = { id: "storyboard", payload: {
              ...clone(document), pages: [...clone(document.pages), {
                id: "layout-page", title: "待排版的一页", hook: "", layoutReviewed: false,
                panels: [panel("layout-first", 0.52), panel("layout-second", 0.05)],
              }],
            } };
            return clone(storyboardCandidate);
          case "comic_renders":
            return clone(jobs);
          case "comic_queue_items":
            return clone(state.queueItems);
          case "comic_queue_selected":
            state.queuedSelections = clone(args.selections);
            for (const selection of args.selections) {
              const item = state.queueItems.find((item) => item.panelId === selection.panelId);
              item.status = "running";
            }
            return args.selections.map((selection: any) => selection.panelId);
          case "comic_visual_state":
            return clone(visual);
          case "comic_visual_update": {
            const update = args.update;
            switch (update.kind) {
              case "mode":
                visual.referenceMode = update.enabled;
                break;
              case "profile":
                visual.profiles.push({ castId: update.castId, appearance: update.appearance, referenceHash: null });
                break;
              case "useSelectedReference": {
                const profile = visual.profiles.find((item) => item.castId === update.castId);
                if (profile) profile.referenceHash = "reference-hash";
                break;
              }
              case "panelLook":
                visual.panelLooks.push({ panelId: update.panelId, castId: update.castId, appearance: update.appearance });
                break;
              case "approveTrial":
                visual.approvedTrials.push("lin");
                break;
            }
            return clone(visual);
          }
          case "comic_checks":
            return document.pages.flatMap((p: any) =>
              p.panels
                .filter((panel: any) => !panel.selectedRenderId)
                .map((panel: any) => ({
                  severity: "error",
                  pageId: p.id,
                  panelId: panel.id,
                  message: "尚未选用画面",
                })),
            );
          case "comic_preview":
            return preview(args.input, args.pageId);
          case "comic_image_config":
            return config;
          case "comic_image_config_save":
            if (state.failImageSave) throw new Error("生图配置保存失败");
            state.savedConfig = args.input;
            if (args.input.apiKey) state.imageKey = args.input.apiKey;
            config = {
              baseUrl: args.input.baseUrl,
              model: args.input.model,
              referenceProtocol: args.input.referenceProtocol,
              supportedSizes: args.input.supportedSizes,
              hasApiKey: !!state.imageKey,
            };
            return config;
          case "comic_image_test":
            state.imageTestCalls++;
            return {
              ok: true,
              message: "生图服务已连接，尚未执行绘制",
              model: config.model,
              latencyMs: 10,
            };
          case "candidate_list":
            return clone(storyboardCandidate ? [storyboardCandidate, ...appendCandidates] : appendCandidates);
          case "comic_render_page": {
            const panels = document.pages.find(
              (p: any) => p.id === args.pageId,
            ).panels;
            const ids = [];
            for (const panel of panels) {
              if (
                panel.selectedRenderId ||
                jobs.some(
                  (j) =>
                    j.panelId === panel.id &&
                    ["queued", "running", "ready"].includes(j.status),
                )
              )
                continue;
              const id = await (window as any).__TAURI_INTERNALS__.invoke(
                "comic_render_start",
                { episodeId: document.id, panelId: panel.id },
              );
              jobs.find((j) => j.id === id).status = "queued";
              ids.push(id);
            }
            return ids;
          }
          case "comic_render_start": {
            const id = `render-${jobs.length + 1}`;
            const job = {
              id,
              episodeId: document.id,
              panelId: args.panelId,
              status: "running",
              inputHash: "hash",
              model: "qwen-image",
              candidateId: `candidate-${id}`,
              reviewStatus: "pending",
              error: "",
              createdAt: new Date().toISOString(),
            };
            jobs.unshift(job);
            window.setTimeout(() => {
              if (job.status === "running") job.status = "ready";
            }, 80);
            return id;
          }
          case "comic_render_cancel":
            jobs.find((j) => j.id === args.renderId).status = "cancelled";
            return null;
          case "comic_asset_data":
            return artwork;
          case "candidate_accept": {
            const append = appendCandidates.findIndex((candidate) => candidate.id === args.id);
            if (append !== -1) {
              const [candidate] = appendCandidates.splice(append, 1);
              document.pages.push(candidate.payload.pages.at(-1));
              document.revision++;
              state.acceptedStoryboardPages.push(candidate.id);
              return { candidate: {}, createdId: document.id };
            }
            if (storyboardCandidate?.id === args.id) {
              document = clone(storyboardCandidate.payload);
              document.revision++;
              storyboardCandidate = null;
              return { candidate: {}, createdId: document.id };
            }
            const job = jobs.find((j) => j.candidateId === args.id);
            job.reviewStatus = "accepted";
            document.pages
              .flatMap((p: any) => p.panels)
              .find((p: any) => p.id === job.panelId).selectedRenderId = job.id;
            document.revision++;
            state.selected = true;
            return { candidate: {}, createdId: document.id };
          }
          case "candidate_reject":
            jobs.find((j) => j.candidateId === args.id).reviewStatus =
              "rejected";
            return {};
          case "comic_export":
            if (
              document.pages.some((p: any) =>
                p.panels.some((panel: any) => !panel.selectedRenderId),
              )
            )
              throw new Error("请先处理缺图");
            state.exported = args.format;
            return [`/stories/rain/exports/comic/page.${args.format}`];
          case "plugin:event|listen":
            return ++callbacks;
          case "plugin:event|unlisten":
            return null;
          default:
            throw new Error(`Unexpected command: ${command}`);
        }
      },
    };
    (window as any).__TAURI_EVENT_PLUGIN_INTERNALS__ = {
      unregisterListener: () => {},
    };
  }, hasProject);
  await page.goto("/");
  if (!hasProject) return;
  await page.getByRole("button", { name: "漫画工坊", exact: true }).click();
  await expect(page.getByRole("heading", { name: "漫画工坊" })).toBeVisible();
  await expect(page.getByAltText("雨中的车站")).toBeVisible();
}

test("comic artwork stays a candidate until the author selects it, then exports", async ({
  page,
}) => {
  await mockComic(page);
  await page.getByRole("button", { name: "选择第 1 格" }).click();
  await page.getByRole("button", { name: "绘制这一格" }).click();
  await expect(page.getByText("绘制中", { exact: true })).toBeVisible();
  await expect
    .poll(() => page.evaluate(() => (window as any).__comicState.selected))
    .toBe(false);
  await expect(page.getByRole("button", { name: "确认选用" })).toBeVisible({
    timeout: 10000,
  });
  await page.getByRole("button", { name: "确认选用" }).click();
  await expect(page.getByText("已选用", { exact: true })).toBeVisible();
  await expect
    .poll(() => page.evaluate(() => (window as any).__comicState.selected))
    .toBe(true);
  await expect(page.getByAltText("雨中的车站")).toHaveJSProperty(
    "complete",
    true,
  );
  await page.getByRole("button", { name: "选择第 2 格" }).click();
  await page.getByRole("button", { name: "绘制这一格" }).click();
  await expect(page.getByRole("button", { name: "确认选用" })).toBeVisible({
    timeout: 10000,
  });
  await page.getByRole("button", { name: "确认选用" }).click();
  await page.getByLabel("导出漫画").selectOption("png");
  await expect(page.getByText(/已导出 1 个文件/)).toBeVisible();
  await expect
    .poll(() => page.evaluate(() => (window as any).__comicState.exported))
    .toBe("png");
  await expect(page.getByLabel("漫画页面画布")).toHaveAttribute(
    "aria-busy",
    "false",
  );
  await expect
    .poll(async () => {
      const src = await page.getByAltText("雨中的车站").getAttribute("src");
      return (decodeURIComponent(src ?? "").match(/<image /g) ?? []).length;
    })
    .toBe(2);
  await expect(page.getByAltText("雨中的车站")).toHaveJSProperty(
    "complete",
    true,
  );
  await page.locator(".comic-inspector").evaluate((element) => {
    element.scrollTop = 0;
  });
  await page.screenshot({
    path: "test-results/comic-desktop.png",
    fullPage: true,
  });
});

test("confirms a visual profile, promotes selected art, and approves the reference trial", async ({ page }) => {
  await mockComic(page);
  await page.getByRole("button", { name: "选择第 1 格" }).click();
  await page.getByRole("button", { name: "绘制这一格" }).click();
  await page.getByRole("button", { name: "确认选用" }).click();
  await page.getByRole("button", { name: "角色", exact: true }).click();
  await page.getByRole("button", { name: "确认角色外貌" }).click();
  await page.getByRole("button", { name: "将当前选稿设为参考图" }).click();
  await page.getByRole("checkbox", { name: "为当前分支启用参考图" }).check();
  await expect(page.getByText(/本话待确认试画/)).toBeVisible();

  await page.getByRole("button", { name: "分镜", exact: true }).click();
  await page.getByLabel("林澈的本格造型").fill("红围巾，右袖撕裂");
  await page.getByRole("button", { name: "保存本格造型" }).click();
  await expect(page.getByLabel("林澈的本格造型")).toHaveValue("红围巾，右袖撕裂");
  await page.getByRole("button", { name: "绘制这一格" }).click();
  await page.getByRole("button", { name: "确认选用" }).click();
  await page.getByRole("button", { name: "确认所选画面的试画" }).click();
  await page.getByRole("button", { name: "角色", exact: true }).click();
  await expect(page.getByText(/本话试画已确认/)).toBeVisible();
});

test("comic lettering, layout history, saving and unsaved navigation", async ({
  page,
}) => {
  await mockComic(page);
  await page.getByRole("button", { name: "选择第 1 格" }).click();
  await page.getByRole("button", { name: "添加气泡" }).click();
  await page.getByLabel("气泡文字").fill("这封信来自明天。");
  await page.getByLabel("气泡字号").fill("24");
  await page.getByLabel("竖排").check();
  await expect(
    page.getByText(/未保存/, { exact: false }).first(),
  ).toBeVisible();
  page.once("dialog", (dialog) => dialog.dismiss());
  await page.getByRole("button", { name: "概览", exact: true }).click();
  await expect(page.getByRole("heading", { name: "漫画工坊" })).toBeVisible();
  await page.getByRole("button", { name: "保存", exact: true }).click();
  await expect(
    page.getByRole("button", { name: "保存", exact: true }),
  ).toBeDisabled();
  await page.getByRole("button", { name: "返回分格" }).click();
  await page.getByLabel("X %", { exact: true }).fill("40");
  await expect(page.getByLabel("X %", { exact: true })).toHaveValue("40");
  await page.getByRole("button", { name: "撤销", exact: true }).click();
  await expect(page.getByLabel("X %", { exact: true })).toHaveValue("52");
  await page.getByRole("button", { name: "重做", exact: true }).click();
  await expect(page.getByLabel("X %", { exact: true })).toHaveValue("40");
  await page.getByRole("button", { name: "保存", exact: true }).click();
  await page.getByRole("button", { name: "概览", exact: true }).click();
  await page.getByRole("button", { name: "漫画工坊", exact: true }).click();
  await page.getByRole("button", { name: "选择第 1 格" }).click();
  await expect(page.getByLabel("X %", { exact: true })).toHaveValue("40");
  await page
    .getByRole("button", { name: "这封信来自明天。", exact: true })
    .click();
  await expect(page.getByLabel("气泡文字")).toHaveValue("这封信来自明天。");
});

test("confirmed storyboard opens layout, where presets and bubble styles can be saved", async ({ page }) => {
  await mockComic(page);
  await page.getByRole("button", { name: "脚本", exact: true }).click();
  await page.getByRole("button", { name: "生成分页分镜", exact: true }).click();
  await page.getByRole("button", { name: "生成候选", exact: true }).click();
  await page.getByRole("button", { name: "确认分镜", exact: true }).click();
  const layout = page.getByRole("region", { name: "分格版式" });
  await expect(page.getByAltText("待排版的一页")).toBeVisible();
  await expect(layout.getByLabel("版式格数")).toHaveValue("2");
  await expect(layout.getByRole("option", { name: "1 格", exact: true })).toBeDisabled();
  await layout.getByRole("button", { name: "斜切双格" }).click();

  await page.getByRole("button", { name: "分镜", exact: true }).click();
  await page.getByRole("button", { name: "添加气泡" }).click();
  await page.getByLabel("气泡文字").fill("这封信来自明天。 ");
  await page.getByRole("button", { name: "布局", exact: true }).click();
  await page.getByLabel("气泡样式").selectOption("burst");
  const confirm = page.getByRole("button", { name: "确认布局并保存" });
  await confirm.click();
  await expect(layout.getByText("已确认", { exact: true })).toBeVisible();
  const savedLayout = () => page.evaluate(() => (window as any).__comicState.savedEpisode.pages[1]);
  expect(await savedLayout()).toMatchObject({ layoutReviewed: true, panels: [
    { id: "layout-first", shape: "slantEnd", bubbles: [{ style: "burst", text: "这封信来自明天。 " }] },
    { id: "layout-second", shape: "slantStart" },
  ] });

  await layout.getByLabel("版式格数").selectOption("4");
  await layout.getByRole("button", { name: "经典四格" }).click();
  await expect(layout.getByText("待确认", { exact: true })).toBeVisible();
  await confirm.click();
  await expect(layout.getByText("已确认", { exact: true })).toBeVisible();
  const updated = await savedLayout();
  expect(updated.panels).toHaveLength(4);
  expect(updated.panels[0]).toMatchObject({ id: "layout-first", bubbles: [{ style: "burst" }] });
  expect(updated.panels[0].rect.x).toBeGreaterThan(updated.panels[1].rect.x);
  expect(updated.panels[2].description).toBe("");
});

test("a panel corner can be dragged and its custom angle saved or reset", async ({ page }) => {
  await mockComic(page);
  await page.getByRole("button", { name: "画面布局", exact: true }).click();
  await page.getByRole("button", { name: "调整分格四角" }).click();
  const corner = page.getByRole("button", { name: "拖动右上角" });
  await corner.scrollIntoViewIfNeeded();
  const position = (await corner.boundingBox())!;
  const x = position.x + position.width / 2;
  const y = position.y + position.height / 2;
  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.mouse.move(x - 30, y + 40, { steps: 5 });
  await page.mouse.up();
  await page.getByRole("button", { name: "确认布局并保存" }).click();
  await expect(page.getByText("已确认", { exact: true })).toBeVisible();

  const savedPanels = () => page.evaluate(() => (window as any).__comicState.savedEpisode.pages[0].panels);
  const [first, second] = await savedPanels();
  expect(first.corners[1][0]).toBeLessThan(1);
  expect(first.corners[1][1]).toBeGreaterThan(0);
  expect(first.description).toContain("未署名");
  expect(second.corners).toBeUndefined();

  await page.getByRole("button", { name: "恢复矩形" }).click();
  await page.getByRole("button", { name: "确认布局并保存" }).click();
  await expect(page.getByText("已确认", { exact: true })).toBeVisible();
  expect((await savedPanels())[0].corners).toBeUndefined();
});

test("two pending append candidates are confirmed in checkbox order", async ({ page }) => {
  await mockComic(page);
  await page.evaluate(() => (window as any).__comicState.seedPendingAppends());
  await page.getByRole("button", { name: "脚本", exact: true }).click();
  await page.getByRole("checkbox", { name: /勾选 列车靠站/ }).check({ timeout: 10_000 });
  await page.getByRole("checkbox", { name: /勾选 打开车厢门/ }).check();
  await page.getByRole("button", { name: "确认所选分镜（2 份）" }).click();
  await expect(page.getByText("已确认 2 份分镜候选")).toBeVisible();
  expect(await page.evaluate(() => (window as any).__comicState.acceptedStoryboardPages)).toEqual(["arrival", "door"]);
  await expect(page.getByRole("button", { name: "第 3 页", exact: true })).toBeVisible();
});

test("concurrent comic saves merge across panels and keep conflicting drafts editable", async ({ page }) => {
  await mockComic(page);
  const savedPanels = () => page.evaluate(() => (window as any).__comicState.savedEpisode.pages[0].panels);
  const remoteEdit = (index: number, text: string) =>
    page.evaluate(([i, value]) => (window as any).__comicState.updateSavedPanel(i, value), [index, text]);
  const save = page.getByRole("button", { name: "保存", exact: true });
  await page.getByRole("button", { name: "选择第 1 格" }).click();
  await page.getByLabel("画面描述").fill("我的第一格");
  await remoteEdit(1, "另外保存的第二格");
  await save.click();
  await expect(save).toBeDisabled();
  expect((await savedPanels()).map((panel: any) => panel.description)).toEqual(["我的第一格", "另外保存的第二格"]);

  await page.getByLabel("画面描述").fill("留在编辑器里的草稿");
  await remoteEdit(0, "另外保存的第一格");
  await save.click();
  await expect(page.getByRole("alert")).toContainText("第 1 页 · 第 1 格 · 画面描述");
  await expect(page.getByLabel("画面描述")).toHaveValue("留在编辑器里的草稿");
  await page.getByRole("button", { name: "冲突处用我的草稿" }).click();
  await expect(page.getByRole("alert")).toHaveCount(0);
  await save.click();
  await expect(save).toBeDisabled();
  expect((await savedPanels()).map((panel: any) => panel.description)).toEqual(["留在编辑器里的草稿", "另外保存的第二格"]);
});

test("comic settings and narrow viewport remain usable", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await mockComic(page);
  await page.getByRole("button", { name: "生图设置", exact: true }).click();
  await page.getByLabel("生图模型名").fill("image-model");
  await page.getByLabel("生图 API Key").fill("test-key-not-a-secret");
  await page.getByRole("button", { name: "保存生图配置" }).click();
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await expect
    .poll(() =>
      page.evaluate(() => (window as any).__comicState.savedConfig.model),
    )
    .toBe("image-model");
  await page.getByRole("button", { name: "选择第 1 格" }).click();
  const overflow = await page.evaluate(
    () => document.documentElement.scrollWidth > window.innerWidth,
  );
  expect(overflow).toBe(false);
  await page.screenshot({
    path: "test-results/comic-mobile.png",
    fullPage: true,
  });
});

test("comic page batch shows queued jobs and permits cancellation", async ({
  page,
}) => {
  await mockComic(page);
  await page.getByRole("button", { name: "选择第 1 格" }).click();
  await page.getByRole("button", { name: "绘制本页缺图" }).click();
  await expect(page.getByText("排队中", { exact: true })).toBeVisible();
  await expect(page.getByRole("button", { name: "绘制这一格" })).toBeDisabled();
  await page.getByRole("button", { name: "取消", exact: true }).click();
  await expect(page.getByText("已取消", { exact: true })).toBeVisible();
  await expect(page.getByRole("button", { name: "绘制这一格" })).toBeEnabled();
});

test("queues a ready redraw and opens a blocked panel's trial", async ({ page }) => {
  await mockComic(page);
  await page.evaluate(() => {
    (window as any).__comicState.queueItems = [
      { pageId: "page1", panelId: "panel1", location: "第 1 页 · 第 1 格",
        reason: "林澈的造型或参考图已变更", status: "ready", inputHash: "redraw-hash", trials: [] },
      { pageId: "page1", panelId: "panel2", location: "第 1 页 · 第 2 格",
        reason: "尚未选用画面", status: "trial", inputHash: "trial-hash",
        trials: [{ pageId: "page1", panelId: "panel2", label: "林澈、安夏同框试画" }] },
    ];
  });
  await page.getByRole("button", { name: /^检查/ }).click();
  await page.getByRole("button", { name: "重新检查" }).click();
  const queue = page.getByRole("region", { name: "绘制与重绘清单" });
  await expect(queue.getByText("林澈的造型或参考图已变更")).toBeVisible();
  await expect(queue.getByRole("checkbox")).toHaveCount(1);
  await queue.getByRole("button", { name: "勾选全部就绪分格" }).click();
  await queue.getByRole("button", { name: "确认入队（1 格）" }).click();
  await expect(queue.getByText("已入队")).toBeVisible();
  expect(await page.evaluate(() => (window as any).__comicState.queuedSelections)).toEqual([
    { panelId: "panel1", inputHash: "redraw-hash" },
  ]);
  await queue.getByRole("button", { name: "林澈、安夏同框试画" }).click();
  await expect(page.getByRole("button", { name: "绘制这一格" })).toBeVisible();
  await expect(page.getByLabel("画面描述")).toBeVisible();
});

test("an outline, project character and prop are saved with a comic storyboard request", async ({ page }) => {
  await mockComic(page);
  await page.getByRole("button", { name: "漫画工坊", exact: true }).click();
  await page.getByRole("button", { name: "新建漫画话", exact: true }).click();
  await page.getByLabel("关联章节大纲", { exact: true }).selectOption("chapter-1");
  await expect(page.getByLabel("新话标题")).toHaveValue("未来的信");
  await page.getByRole("button", { name: "创建", exact: true }).click();
  await expect(page.getByLabel("本话脚本")).toHaveValue(/章末钩子：空轨上亮起车灯/);
  await page.getByText("本话资料 · 已引用 0 / 12").click();
  await page.getByLabel("引用本话资料").selectOption("knowledge:ticket");
  await page.getByRole("button", { name: "角色", exact: true }).click();
  await page.getByLabel("从项目人物添加").selectOption("project-lin");
  await expect(page.getByText("关联项目人物：林澈")).toBeVisible();
  await page.getByLabel("林澈的外貌").fill("左眉浅疤，黑短发");
  await page.getByRole("button", { name: "脚本", exact: true }).click();
  await page.getByRole("button", { name: "生成分页分镜", exact: true }).click();
  await page.getByRole("button", { name: "追加 10 页" }).click();
  await expect(page.getByLabel("本批追加页数")).toHaveValue("10");
  await page.getByLabel("本批写到话末（使用章末钩子）").uncheck();
  await page.getByRole("button", { name: "生成候选", exact: true }).click();
  await expect.poll(() => page.evaluate(() => {
    const { savedEpisode, storyboardRequest } = (window as any).__comicState;
    return { outlineId: savedEpisode.outlineId, cast: savedEpisode.cast, references: savedEpisode.references, storyboardRequest };
  })).toMatchObject({
    outlineId: "chapter-1",
    cast: [{ name: "林澈", sourceCharacterId: "project-lin", appearance: "左眉浅疤，黑短发" }],
    references: [{ kind: "knowledge", id: "ticket" }],
    storyboardRequest: { episodeId: "new", pageCount: 10, finishEpisode: false },
  });
});

test("model settings expose and preserve independent text, image and embedding keys", async ({
  page,
}) => {
  await mockComic(page);
  await page.getByRole("button", { name: "模型与 API", exact: true }).click();
  await expect(
    page.getByRole("heading", { name: "模型与 API", exact: true }),
  ).toBeVisible();
  await page
    .getByLabel("文本 API Key", { exact: true })
    .fill("text-only-fixture");
  await page
    .getByLabel("生图 API Key", { exact: true })
    .fill("image-only-fixture");
  await expect(
    page.getByText("生图尺寸按每个分格的宽高比自动匹配。"),
  ).toBeVisible();
  await page.getByText("尺寸兼容设置", { exact: true }).click();
  await page
    .getByLabel("服务支持的尺寸", { exact: true })
    .fill("1536x1024，1024x1536");
  const referenceProtocol = page.getByLabel("参考图协议", { exact: true });
  await expect(referenceProtocol).toHaveValue("auto");
  await referenceProtocol.selectOption("bailianGenerations");
  await page.getByRole("button", { name: "保存文本配置" }).click();
  await expect(page.getByLabel("文本 API Key", { exact: true })).toHaveValue(
    "",
  );
  await expect(page.getByLabel("生图 API Key", { exact: true })).toHaveValue(
    "image-only-fixture",
  );
  expect(
    await page.evaluate(() => (window as any).__comicState.savedConfig),
  ).toBeNull();
  await page.getByRole("button", { name: "保存生图配置" }).click();
  await expect(page.getByLabel("生图 API Key", { exact: true })).toHaveValue(
    "",
  );
  expect(
    await page.evaluate(() => (window as any).__comicState.savedConfig.supportedSizes),
  ).toEqual(["1536x1024", "1024x1536"]);
  await page.getByLabel("Embedding 模式", { exact: true }).selectOption("api");
  await page.getByLabel("Embedding 模型", { exact: true }).fill("embed-model");
  await page
    .getByLabel("Embedding Base URL", { exact: true })
    .fill("https://embedding.example/v1");
  await page
    .getByLabel("Embedding 凭据", { exact: true })
    .selectOption("independent");
  await page
    .getByLabel("Embedding API Key", { exact: true })
    .fill("embedding-only-fixture");
  await page.getByRole("button", { name: "保存检索配置" }).click();
  await expect(
    page.getByText("Embedding 配置已保存", { exact: true }),
  ).toBeVisible();
  expect(
    await page.evaluate(() => {
      const s = (window as any).__comicState;
      return { text: s.textKey, image: s.imageKey, embedding: s.embeddingKey };
    }),
  ).toEqual({
    text: "text-only-fixture",
    image: "image-only-fixture",
    embedding: "embedding-only-fixture",
  });
  await expect(
    page.getByLabel("Embedding API Key", { exact: true }),
  ).toHaveValue("");
  await page.getByRole("button", { name: "检查生图连接" }).click();
  await expect(page.getByText(/生图服务已连接，尚未执行绘制/)).toBeVisible();
  await page.getByRole("button", { name: "漫画工坊", exact: true }).click();
  await page.getByRole("button", { name: "模型与 API", exact: true }).click();
  await expect(page.getByText("文本密钥已保存", { exact: true })).toBeVisible();
  await expect(page.getByText("生图密钥已保存", { exact: true })).toBeVisible();
  await expect(referenceProtocol).toHaveValue("bailianGenerations");
  await expect(page.getByLabel("Embedding 凭据", { exact: true })).toHaveValue(
    "independent",
  );
  await expect(page.getByLabel("文本 API Key", { exact: true })).toHaveValue(
    "",
  );
  await expect(page.getByLabel("生图 API Key", { exact: true })).toHaveValue(
    "",
  );
  await page.locator("main").evaluate((element) => {
    element.scrollTop = 0;
  });
  await page.screenshot({
    path: "test-results/model-settings-desktop.png",
    fullPage: true,
  });
});

test("failed configuration saves never test an older credential", async ({
  page,
}) => {
  await mockComic(page);
  await page.getByRole("button", { name: "模型与 API", exact: true }).click();
  await page.evaluate(() => {
    const s = (window as any).__comicState;
    s.failTextSave = true;
    s.failImageSave = true;
  });
  await page
    .getByLabel("文本 API Key", { exact: true })
    .fill("new-text-fixture");
  await page.getByRole("button", { name: "测试文本连接" }).click();
  await expect(
    page.getByText("文本配置保存失败", { exact: true }),
  ).toBeVisible();
  await page.getByRole("button", { name: "检查生图连接" }).click();
  await expect(
    page.getByText("生图配置保存失败", { exact: true }),
  ).toBeVisible();
  await page.evaluate(() => {
    const s = (window as any).__comicState;
    s.failTextSave = false;
    s.failEmbeddingSave = true;
  });
  await page.getByLabel("Embedding 模式", { exact: true }).selectOption("api");
  await page.getByLabel("Embedding 模型", { exact: true }).fill("embed-model");
  await page
    .getByLabel("Embedding 凭据", { exact: true })
    .selectOption("independent");
  await page
    .getByLabel("Embedding API Key", { exact: true })
    .fill("new-embedding-fixture");
  await page
    .getByRole("button", { name: "测试 Embedding", exact: true })
    .click();
  await expect(
    page.getByText("检索密钥保存失败", { exact: true }),
  ).toBeVisible();
  expect(
    await page.evaluate(() => {
      const s = (window as any).__comicState;
      return [s.textTestCalls, s.imageTestCalls, s.embeddingTestCalls];
    }),
  ).toEqual([0, 0, 0]);
  await expect(page.getByLabel("文本 API Key", { exact: true })).toHaveValue(
    "new-text-fixture",
  );
  await expect(
    page.getByLabel("Embedding API Key", { exact: true }),
  ).toHaveValue("new-embedding-fixture");
});

test("all model keys can be configured before creating a project", async ({
  page,
}) => {
  await mockComic(page, false);
  await page.getByPlaceholder("例如：雨夜的第七封信").fill("未创建的漫画项目");
  await page.getByRole("button", { name: "模型与 API", exact: true }).click();
  const dialog = page.getByRole("dialog");
  await expect(
    dialog.getByLabel("文本 API Key", { exact: true }),
  ).toBeVisible();
  await dialog
    .getByLabel("生图 API Key", { exact: true })
    .fill("before-project-fixture");
  await dialog.getByRole("button", { name: "保存生图配置" }).click();
  await expect(
    dialog.getByText("生图配置已保存", { exact: true }),
  ).toBeVisible();
  await dialog.getByRole("button", { name: "关闭", exact: true }).click();
  await expect(page.getByPlaceholder("例如：雨夜的第七封信")).toHaveValue(
    "未创建的漫画项目",
  );
});

test("model settings fit a narrow viewport", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await mockComic(page);
  await page.getByRole("button", { name: "模型与 API", exact: true }).click();
  await expect(page.getByLabel("生图 API Key", { exact: true })).toBeAttached();
  expect(
    await page.evaluate(
      () => document.documentElement.scrollWidth > window.innerWidth,
    ),
  ).toBe(false);
  await page.screenshot({
    path: "test-results/model-settings-mobile.png",
    fullPage: true,
  });
});

# CanonWeave Comic · 漫画工作室

CanonWeave Comic 是本地优先的 AI 分页漫画工作室。你可以从脚本或章节大纲生成分镜，逐格绘制和选稿，添加对白，最后导出 PNG 成页或整话 PDF。也可以手动分格、导入画面、排字和导出。

[快速启动](#快速启动) · [配置模型](#配置模型) · [制作十页漫画](#制作十页漫画) · [角色一致性与返工](#角色一致性与返工) · [项目数据与备份](#项目数据与备份)

## 快速启动

从源码运行需要 Node.js 20.19+ 或 22.12+、Rust 1.90+ 和 Tauri 2 对应的系统依赖。

| 系统 | 启动方式 |
| --- | --- |
| macOS | 双击 `CanonWeave.command`，或运行 `./quick-start.sh` |
| Windows | 双击 `CanonWeave.cmd`，或在 PowerShell 运行 `.\quick-start.ps1` |
| Linux | 安装系统依赖及钥匙串服务后运行 `./quick-start.sh` |

启动脚本检查环境、安装缺失的 npm 依赖并打开桌面应用。安装过依赖后也可以运行 `npm start`。浏览器预览模式 `./quick-start.sh --web` 适合查看界面，打开本地项目需要桌面应用。

## 配置模型

在主导航「模型与 API」为所需功能填写 **Base URL、模型名和 API Key**。Base URL 填服务 API 根地址，例如 `https://api.openai.com/v1`。文本和生图可以用不同服务。

| 能力 | 所需接口 | 用途 |
| --- | --- | --- |
| 文本 | `POST /chat/completions`，支持流式响应 | 生成脚本、分页分镜、Agent 对话 |
| 生图 | `POST /images/generations`，返回 `data[0].url` 或 `data[0].b64_json` | 用画面描述逐格绘制 |
| 参考图生图 | `POST /images/edits`，支持 JSON 和 Base64 图片 | 可选，用角色参考图保持外貌一致 |
| 语义检索 | `POST /embeddings` | 可选，也可切换本地模式。关闭后仍可用全文和图谱检索 |

密钥保存在系统钥匙串，每组单独保存。密钥输入留空会保留该组现有密钥。Embedding 的 API 模式可以使用文本密钥或独立密钥。手动分镜、导入 PNG/JPEG/WebP、排字和导出可以离线完成。

## 制作十页漫画

1. **新建一话。** 打开或创建项目，在「漫画工坊」新建一话。填写本话脚本，或关联当前分支已确认的章纲，再补充冲突、结尾和希望读者何时知道哪些信息。
2. **准备出场人物。** 在「角色」关联项目人物，确认外貌并填写本话服装。在「本话资料」按需加入重要地点、物件、事件和伏笔。
3. **生成分镜。** 打开「脚本 → 生成分页分镜」，选择「追加 10 页」。空白话会从第一页开始，已有页稿时会从后面续写。模型先规划十页节拍，再按 4、3、3 页分段生成。全部通过校验后会得到一份候选。页数可在 1–12 页之间调整，也可以多次追加。关联章纲并打算写到话末时，勾选「本批写到话末（使用章末钩子）」。
4. **审阅并绘制。** 检查候选的翻页节奏、出场人物和对白，再确认分镜。先点「绘制这一格」试画，选稿后可点「绘制本页缺图」，或在「检查」勾选跨页分格。每张生成图需由作者选用后才进入成页。
5. **排字和导出。** 添加对白、旁白、思考或拟声词，可调整横竖排、字号、气泡尾巴和裁切。在「检查」处理缺图、过期画面和文字溢出，再导出 PNG 或整话 PDF。文件位于项目目录的 `exports/comic-…/`。

### 角色一致性与返工

- 同一分支内，关联同一项目人物的各话可以复用确认过的固定外貌和参考图。每话可单独设定服装，每格可补充伤痕、换装和随身物。
- 参考图可从本机导入，也可用已选用的单人分格。在「角色」启用参考图后，应用会把该格出场人物的参考图发送给配置的生图服务。
- 根据「检查」里的入口逐项核对近景、远景和多人同框，选稿后在分格面板确认试画。同框按实际人物组合确认。已就绪格可独立排队。
- 修改外貌、参考图或本格造型后，「绘制与重绘清单」会列出受影响的选稿和原因。勾选后确认入队，原图继续显示，直到作者选用新候选。原裁切和气泡可继续使用。

绘制队列最多同时处理两格。失败、取消或中断后可手动重试。重开项目时需要作者重新发起中断的任务。

## 常见问题

| 情况 | 处理方式 |
| --- | --- |
| 生图连接检查失败 | 连接检查只查询 `GET /models`。如果服务省略此接口，用单格绘制验证接口和模型名。 |
| 生图服务拒绝尺寸 | 在「生图设置 → 尺寸兼容设置」填写服务支持的尺寸。应用会按分格宽高比选择尺寸。 |
| 参考图请求失败 | 确认服务支持 JSON 版 `/images/edits`，也可在「角色」切换为文字档案绘制。 |
| 导出提示字体不可用 | 安装气泡所需的系统字体，中文可用 Noto CJK。PDF 每页是一张栅格化图像。 |
| 分格画好后仍显示待处理 | 打开「检查」查看是待选稿、待确认试画，还是角色资料已变更。 |

## 项目数据与备份

项目目录包含 `project.json`、`narrative.sqlite`，以及导入资料、素材和导出目录。SQLite 保存分镜、候选、版本和素材引用，图片文件保存在 `assets/comic/`。**关闭应用后备份整个项目目录**，这样数据库和图片可以一起恢复。旧项目打开时会自动升级数据库结构。

漫画话按故事分支保存。新分支从空漫画列表开始，可以在原分支继续打开原有页稿。API Key 仍在系统钥匙串中，换设备恢复项目后需要重新配置。

## 叙事资料与脚本工具

可以从一句话开始构建故事蓝本，也可以导入 TXT、Markdown 或 DOCX 旧稿。人物、知识域、双时间线和伏笔可供分镜引用，抽取和 Agent 建议由作者审核后进入项目。正文工坊支持按章起草和修订，并可将叙事资料导出为 Markdown 或 DOCX。

![项目概览，使用测试数据](docs/images/overview.png)

## 开发与维护

| 代码位置 | 职责 |
| --- | --- |
| `src/features/comic/` | 漫画工坊、画布和绘制清单，维护当前编辑及筛选状态 |
| `src/lib/ipc.ts`、`src/lib/bindings.ts` | 桌面调用封装与生成的类型 |
| `src-tauri/src/commands/comic.rs` | 命令入口、项目上下文、候选落库与绘制队列调度 |
| `src-tauri/src/comic_storyboard.rs` | 页纲、分段续写、模型重试和输出校验 |
| `src-tauri/src/comic.rs` | 漫画持久化、绘制版本、素材、SVG 排版与导出 |
| `src-tauri/src/comic_sources.rs`、`src-tauri/src/comic_visual.rs` | 已确认的叙事资料、角色参考图和试画状态 |
| `src-tauri/migrations/` | SQLite 数据库升级 |

界面通过 Tauri 命令访问项目。分镜服务产出待审页稿，作者确认后由 Rust 写入项目。画布预览与导出共用 SVG 排版，Wiki 和检索索引可从确认资料重建。

```bash
npm run build
npx playwright test
(cd src-tauri && cargo test && cargo check)
```

`./quick-start.sh --build` 可构建发行版。修改 IPC 签名或类型后，在 `src-tauri/` 运行 `cargo test bindings_tests::export_typescript_bindings -- --exact` 更新前端绑定。

### Linux 桌面依赖

按发行版安装 Tauri 系统依赖。Debian/Ubuntu 常用的开发包包括 `libwebkit2gtk-4.1-dev`、`libgtk-3-dev`、`libayatana-appindicator3-dev`、`librsvg2-dev`、`libdbus-1-dev` 和 `pkg-config`。

### Linux 系统钥匙串

保存 API Key 需要当前用户的 D-Bus 会话提供 `org.freedesktop.secrets`。Ubuntu/Debian 桌面可安装 GNOME Keyring。

```bash
sudo apt install gnome-keyring libsecret-tools
```

安装后注销并重新登录，在同一桌面会话中启动应用。首次保存密钥时，按系统提示初始化或解锁钥匙串。可以用下面的命令检查当前会话的服务状态。

```bash
busctl --user status org.freedesktop.secrets
```

也可以继续使用其他兼容 Secret Service 的钥匙串。SSH、容器和精简桌面环境需要可用的用户 D-Bus 会话及钥匙串服务。

### macOS 开发签名

如果每次重新编译后系统都要求授权读取 API Key，可以用稳定的 Apple Development 证书签名。在 Xcode 的 **Settings → Accounts → Manage Certificates** 添加证书。开发启动脚本会使用该证书，也可以通过 `CANONWEAVE_SIGNING_IDENTITY` 指定证书名称。第一次读取密钥时可按系统提示选择「始终允许」。

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use tauri::{Emitter, Manager, State};

use crate::{comic, domain::*, error::IpcResult, state::AppState};

#[tauri::command]
#[specta::specta]
pub fn comic_episodes(state: State<'_, AppState>) -> IpcResult<Vec<ComicEpisode>> {
    state
        .with_project(|p| comic::list(&p.conn, &p.summary.id))
        .map_err(|e| e.to_string())
}

#[tauri::command]
#[specta::specta]
pub fn comic_project_sources(state: State<'_, AppState>) -> IpcResult<ComicProjectSources> {
    state
        .with_project(|p| crate::comic_sources::catalog(&p.conn, &p.summary.id))
        .map_err(|e| e.to_string())
}

#[tauri::command]
#[specta::specta]
pub fn comic_episode_save(
    state: State<'_, AppState>,
    input: ComicEpisode,
) -> IpcResult<ComicEpisode> {
    state
        .with_project(|p| comic::save(&p.conn, &p.summary.id, &input))
        .map_err(|e| e.to_string())
}

#[tauri::command]
#[specta::specta]
pub fn comic_image_config(state: State<'_, AppState>) -> ComicImageConfig {
    state.image_store.load()
}

#[tauri::command]
#[specta::specta]
pub fn comic_image_config_save(
    state: State<'_, AppState>,
    input: ComicImageConfigInput,
) -> IpcResult<ComicImageConfig> {
    state.image_store.save(&input).map_err(|e| e.to_string())
}

#[tauri::command]
#[specta::specta]
pub async fn comic_image_test(state: State<'_, AppState>) -> IpcResult<ModelTestResult> {
    let config = state.image_store.load();
    comic::image_url(&config.base_url).map_err(|e| e.to_string())?;
    let key = state.image_store.api_key().map_err(|e| e.to_string())?;
    Ok(comic::test_image_service(&config, &key).await)
}

#[tauri::command]
#[specta::specta]
pub fn comic_renders(
    state: State<'_, AppState>,
    episode_id: String,
) -> IpcResult<Vec<ComicRender>> {
    state
        .with_project(|p| comic::renders(&p.conn, &p.summary.id, &episode_id))
        .map_err(|e| e.to_string())
}

#[tauri::command]
#[specta::specta]
pub fn comic_render_start(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    episode_id: String,
    panel_id: String,
) -> IpcResult<String> {
    enqueue(app, state.inner(), episode_id, panel_id, None)
}

fn enqueue(
    app: tauri::AppHandle,
    state: &AppState,
    episode_id: String,
    panel_id: String,
    expected_input: Option<&str>,
) -> IpcResult<String> {
    let config = state.image_store.load();
    comic::image_url(&config.base_url).map_err(|e| e.to_string())?;
    let key = state.image_store.api_key().map_err(|e| e.to_string())?;
    let cancel = Arc::new(AtomicBool::new(false));
    let mut cancellations = state
        .cancellations
        .lock()
        .map_err(|_| "取消状态锁已损坏".to_string())?;
    let (root, pid, rid, drawing) = state
        .with_project(|p| {
            if let Some(expected) = expected_input {
                let doc = comic::get(&p.conn, &p.summary.id, &episode_id)?;
                let panel = comic::panel(&doc, &panel_id)?;
                let jobs = comic::renders(&p.conn, &p.summary.id, &episode_id)?;
                let item =
                    comic::queue_item(&p.conn, &p.summary.id, &doc, panel, &jobs, &config.model)?;
                if !item.is_some_and(|item| item.status == "ready" && item.input_hash == expected) {
                    return Err(crate::error::AppError::Message(
                        "分格输入或就绪状态已变化，请重新检查".into(),
                    ));
                }
            }
            let (rid, drawing) = comic::start_render(
                &p.conn,
                &p.summary.id,
                &episode_id,
                &panel_id,
                &config.model,
                Some(&p.root),
            )?;
            Ok((p.root.clone(), p.summary.id.clone(), rid, drawing))
        })
        .map_err(|e| e.to_string())?;
    cancellations.insert(format!("comic:{rid}"), cancel.clone());
    let result = rid.clone();
    let slots = state.image_slots.clone();
    tauri::async_runtime::spawn(async move {
        // The job owns its original project path; closing/switching projects cannot redirect its output.
        let response=async {
            let _permit=tokio::select! {
                permit=slots.acquire_owned() => permit.map_err(|_| crate::error::AppError::Message("生图队列已关闭".into()))?,
                _=async { while !cancel.load(Ordering::Relaxed) { tokio::time::sleep(std::time::Duration::from_millis(100)).await; } } => return Err(crate::error::AppError::Message("已取消".into())),
            };
            if cancel.load(Ordering::Relaxed) { return Err(crate::error::AppError::Message("已取消".into())); }
            {
                let conn=crate::db::open(&root.join("narrative.sqlite"))?;
                if !comic::begin_render(&conn,&rid)? { return Err(crate::error::AppError::Message("任务已取消或中断".into())); }
            }
            let _=app.emit("comic://changed",serde_json::json!({"episodeId":episode_id,"renderId":rid}));
            comic::generate_image(&config, &key, &drawing, cancel.clone()).await
        }.await;
        let completed = (|| -> crate::error::AppResult<()> {
            let conn = crate::db::open(&root.join("narrative.sqlite"))?;
            if cancel.load(Ordering::Relaxed) {
                conn.execute("UPDATE comic_render SET status='cancelled',finished_at=?2 WHERE id=?1 AND status IN ('queued','running')",rusqlite::params![rid,crate::now()])?;
            } else {
                match response {
                    Ok(raw) => {
                        if let Err(error) = comic::finish_render(&conn, &root, &pid, &rid, &raw) {
                            conn.execute("UPDATE comic_render SET status='failed',error=?2,finished_at=?3 WHERE id=?1 AND status='running'",rusqlite::params![rid,error.to_string(),crate::now()])?;
                        }
                    }
                    Err(error) => {
                        conn.execute("UPDATE comic_render SET status='failed',error=?2,finished_at=?3 WHERE id=?1 AND status IN ('queued','running')",rusqlite::params![rid,error.to_string(),crate::now()])?;
                    }
                }
            }
            Ok(())
        })();
        let _=app.emit("comic://changed",serde_json::json!({"episodeId":episode_id,"renderId":rid,"error":completed.err().map(|e| e.to_string())}));
        if let Ok(mut entries) = app.state::<AppState>().cancellations.lock() {
            entries.remove(&format!("comic:{rid}"));
        }
    });
    Ok(result)
}

#[tauri::command]
#[specta::specta]
pub fn comic_render_page(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    episode_id: String,
    page_id: String,
) -> IpcResult<Vec<String>> {
    let ids = state
        .with_project(|p| {
            let doc = comic::get(&p.conn, &p.summary.id, &episode_id)?;
            let page = doc
                .pages
                .iter()
                .find(|page| page.id == page_id)
                .ok_or_else(|| crate::error::AppError::Message("找不到页面".into()))?;
            let jobs = comic::renders(&p.conn, &p.summary.id, &episode_id)?;
            let model = state.image_store.load().model;
            let mut ids = Vec::new();
            for panel in page
                .panels
                .iter()
                .filter(|panel| panel.selected_render_id.is_none())
            {
                if let Some(item) =
                    comic::queue_item(&p.conn, &p.summary.id, &doc, panel, &jobs, &model)?
                {
                    if item.status == "ready" {
                        ids.push(ComicQueueSelection {
                            panel_id: item.panel_id,
                            input_hash: item.input_hash,
                        });
                    }
                }
            }
            Ok(ids)
        })
        .map_err(|e| e.to_string())?;
    queue_selected(app, state.inner(), episode_id, ids)
}

#[derive(serde::Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ComicQueueSelection {
    panel_id: String,
    input_hash: String,
}

#[tauri::command]
#[specta::specta]
pub fn comic_queue_items(
    state: State<'_, AppState>,
    episode_id: String,
) -> IpcResult<Vec<comic::ComicQueueItem>> {
    let model = state.image_store.load().model;
    state
        .with_project(|p| {
            let doc = comic::get(&p.conn, &p.summary.id, &episode_id)?;
            comic::queue_items(&p.conn, &p.summary.id, &doc, &model)
        })
        .map_err(|error| error.to_string())
}

#[tauri::command]
#[specta::specta]
pub fn comic_queue_selected(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    episode_id: String,
    selections: Vec<ComicQueueSelection>,
) -> IpcResult<Vec<String>> {
    queue_selected(app, state.inner(), episode_id, selections)
}

fn queue_selected(
    app: tauri::AppHandle,
    state: &AppState,
    episode_id: String,
    selections: Vec<ComicQueueSelection>,
) -> IpcResult<Vec<String>> {
    let mut jobs = Vec::new();
    for selection in selections {
        match enqueue(
            app.clone(),
            state,
            episode_id.clone(),
            selection.panel_id,
            Some(&selection.input_hash),
        ) {
            Ok(id) => jobs.push(id),
            Err(error) => return Err(format!("已排队 {} 格，其余未开始：{error}", jobs.len())),
        }
    }
    Ok(jobs)
}

#[tauri::command]
#[specta::specta]
pub fn comic_render_cancel(state: State<'_, AppState>, render_id: String) -> IpcResult<()> {
    state.with_project(|p| {
        let eid:String=p.conn.query_row("SELECT episode_id FROM comic_render WHERE id=?1 AND project_id=?2",rusqlite::params![render_id,p.summary.id],|r| r.get(0))?;
        comic::get(&p.conn,&p.summary.id,&eid)?;
        p.conn.execute("UPDATE comic_render SET status='cancelled',finished_at=?2 WHERE id=?1 AND status IN ('queued','running')",rusqlite::params![render_id,crate::now()])?;
        Ok(())
    }).map_err(|e| e.to_string())?;
    if let Some(cancel) = state
        .cancellations
        .lock()
        .map_err(|_| "取消状态锁已损坏".to_string())?
        .get(&format!("comic:{render_id}"))
    {
        cancel.store(true, Ordering::Relaxed);
    }
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn comic_art_select(state: State<'_, AppState>, render_id: String) -> IpcResult<ComicEpisode> {
    state.with_project(|p| {
        let tx=p.conn.unchecked_transaction()?;
        let status:Option<String>=tx.query_row("SELECT c.status FROM comic_render r LEFT JOIN candidate c ON c.id=r.candidate_id WHERE r.id=?1 AND r.project_id=?2",rusqlite::params![render_id,p.summary.id],|r| r.get(0))?;
        if status.as_deref()!=Some("accepted") { return Err(crate::error::AppError::Message("请先确认这一版画面候选".into())); }
        let eid=comic::select_art(&tx,&p.summary.id,&render_id)?;
        tx.execute("INSERT INTO audit_log(id,project_id,action,subject,created_at) VALUES(?1,?2,'comic_art_select',?3,?4)",rusqlite::params![uuid::Uuid::new_v4().to_string(),p.summary.id,render_id,crate::now()])?;
        tx.commit()?;
        comic::get(&p.conn,&p.summary.id,&eid)
    }).map_err(|e| e.to_string())
}

#[tauri::command]
#[specta::specta]
pub fn comic_asset_data(state: State<'_, AppState>, render_id: String) -> IpcResult<String> {
    state
        .with_project(|p| comic::asset_data(&p.conn, &p.root, &p.summary.id, &render_id))
        .map_err(|e| e.to_string())
}

#[tauri::command]
#[specta::specta]
pub fn comic_preview(
    state: State<'_, AppState>,
    input: ComicEpisode,
    page_id: String,
) -> IpcResult<String> {
    state
        .with_project(|p| {
            comic::get(&p.conn, &p.summary.id, &input.id)?;
            comic::page_svg(&p.conn, &p.root, &p.summary.id, &input, &page_id)
        })
        .map_err(|e| e.to_string())
}

#[tauri::command]
#[specta::specta]
pub fn comic_checks(state: State<'_, AppState>, episode_id: String) -> IpcResult<Vec<ComicCheck>> {
    state
        .with_project(|p| {
            let doc = comic::get(&p.conn, &p.summary.id, &episode_id)?;
            comic::checks(&p.conn, &p.summary.id, &doc)
        })
        .map_err(|e| e.to_string())
}

#[tauri::command]
#[specta::specta]
pub async fn comic_export(
    state: State<'_, AppState>,
    episode_id: String,
    format: String,
) -> IpcResult<Vec<String>> {
    let (root, pid) = state
        .with_project(|p| {
            comic::get(&p.conn, &p.summary.id, &episode_id)?;
            Ok((p.root.clone(), p.summary.id.clone()))
        })
        .map_err(|e| e.to_string())?;
    tauri::async_runtime::spawn_blocking(move || {
        let conn = crate::db::open(&root.join("narrative.sqlite")).map_err(|e| e.to_string())?;
        comic::export(&conn, &root, &pid, &episode_id, &format).map_err(|e| e.to_string())
    })
    .await
    .map_err(|_| "导出任务意外结束".to_string())?
}

#[tauri::command]
#[specta::specta]
pub fn comic_art_import(
    state: State<'_, AppState>,
    episode_id: String,
    panel_id: String,
    path: String,
) -> IpcResult<()> {
    state
        .with_project(|p| {
            let path = std::path::Path::new(&path);
            if std::fs::metadata(path)?.len() > 32 * 1024 * 1024 {
                return Err(crate::error::AppError::Message("图片超过 32 MB".into()));
            }
            let raw = std::fs::read(path)?;
            let (rid, _) = comic::start_render(
                &p.conn,
                &p.summary.id,
                &episode_id,
                &panel_id,
                "author-import",
                None,
            )?;
            comic::begin_render(&p.conn, &rid)?;
            if let Err(error) = comic::finish_render(&p.conn, &p.root, &p.summary.id, &rid, &raw) {
                p.conn.execute(
                    "UPDATE comic_render SET status='failed',error=?2,finished_at=?3 WHERE id=?1",
                    rusqlite::params![rid, error.to_string(), crate::now()],
                )?;
                return Err(error);
            }
            Ok(())
        })
        .map_err(|e| e.to_string())
}

#[tauri::command]
#[specta::specta]
pub async fn comic_storyboard_generate(
    state: State<'_, AppState>,
    episode_id: String,
    page_count: i32,
    instruction: String,
    finish_episode: Option<bool>,
) -> IpcResult<Candidate> {
    if !(1..=12).contains(&page_count) {
        return Err("每批生成 1–12 页，可分批追加，不限制整话总页数".into());
    }
    let client = super::seed::require_client(&state).map_err(|e| e.to_string())?;
    let (root, pid, mut doc, context, storyboard) = state
        .with_project(|p| {
            let doc = comic::get(&p.conn, &p.summary.id, &episode_id)?;
            let context = crate::comic_sources::storyboard_context(&p.conn, &p.summary.id, &doc)?;
            let storyboard =
                crate::comic_visual::storyboard_document(&p.conn, &p.summary.id, &doc)?;
            Ok((
                p.root.clone(),
                p.summary.id.clone(),
                doc,
                context,
                storyboard,
            ))
        })
        .map_err(|e| e.to_string())?;
    let example = serde_json::json!({"pages":[{"title":"开场","hook":"翻页悬念","panels":[{"purpose":"建立悬念","shot":"wide","description":"具体画面、动作与表情","castIds":[],"rect":{"x":0.04,"y":0.04,"width":0.92,"height":0.42},"bubbles":[{"kind":"speech","speaker":"","text":"简短对白","rect":{"x":0.1,"y":0.1,"width":0.25,"height":0.1},"fontSize":26,"vertical":false,"tailX":0.3,"tailY":0.3}]}]}]});
    let pacing = match finish_episode {
        Some(true) => "本批是本话结尾：若章纲有章末钩子，用末页可视化呈现，填写末页 hook。",
        Some(false) => "本批不是本话结尾：只推进到本批指定的情节，留出续接空间，不提前演出章末钩子或揭示后续秘密。",
        None => "依本批要求分配进度；只有在这一批写到话末时，才呈现章末钩子。",
    };
    let messages = vec![
        crate::llm::ChatTurn::system(format!(
            "你是漫画编剧和分镜师。输出严格 JSON，格式参考：{example}。本批必须恰好 {page_count} 页，追加到现有页面后。\n\
             每格一个可画动作；按本话阅读方向排列 panels。所有 rect 和尾巴坐标按整页 0–1 归一化，格子不重叠并留白边；每页格数按叙事决定。\n\
             castIds 只能引用本话角色视觉档案的 ID，不使用项目人物 ID。气泡说话人用视觉档案中的姓名，不附加括号和别名。对白短，气泡留足空间，不把对白写入画面描述。情节必须读懂的日期、站名等文字由对白或旁白给出；画面描述不要要求生图生成可辨识文字。\n\
             遵守作者守则，以作者编辑的本话脚本与本批要求为叙事范围。用关联章纲把握因果和读者揭示顺序；用已关联人物的动机、言语习惯和禁忌保持一致。\n\
             只在当前剧情需要时使用选定的设定、事件和伏笔；把应入画的细节写进画面描述，不能只写成资料名称。引用伏笔并不授权提前兑现；按章纲及兑现时机控制揭示。{pacing}\n\
             不要返回 selectedRenderId、revision 或图片路径。"
        )),
        crate::llm::ChatTurn::user(format!(
            "当前这一话（已有页面保留）：{}\n本话关联项目资料：{context}\n本批要求：{instruction}",
            serde_json::to_string(&storyboard).map_err(|e| e.to_string())?,
        )),
    ];
    let raw = client
        .complete_streaming(&messages, 12000)
        .await
        .map_err(|e| e.to_string())?;
    let value: serde_json::Value = crate::llm::parse_json_loose(&raw).map_err(|e| e.to_string())?;
    let mut pages: Vec<ComicPage> =
        serde_json::from_value(value["pages"].clone()).map_err(|e| format!("分镜格式无效：{e}"))?;
    if pages.len() != page_count as usize {
        return Err("模型返回的页数不完整，请重试或减少每批页数".into());
    }
    for page in &mut pages {
        page.id.clear();
        for panel in &mut page.panels {
            panel.id.clear();
            panel.selected_render_id = None;
            for bubble in &mut panel.bubbles {
                bubble.id.clear();
            }
        }
    }
    doc.pages.extend(pages);
    comic::normalize(&mut doc);
    let conn = crate::db::open(&root.join("narrative.sqlite")).map_err(|e| e.to_string())?;
    comic::propose_storyboard(&conn, &pid, &doc).map_err(|e| e.to_string())
}

#[tauri::command]
#[specta::specta]
pub fn comic_visual_state(
    state: State<'_, AppState>,
    episode_id: String,
) -> IpcResult<crate::comic_visual::VisualState> {
    let model = state.image_store.load().model;
    state
        .with_project(|p| {
            let doc = comic::get(&p.conn, &p.summary.id, &episode_id)?;
            crate::comic_visual::state(&p.conn, &p.summary.id, &doc, &model)
        })
        .map_err(|error| error.to_string())
}

#[tauri::command]
#[specta::specta]
pub fn comic_visual_update(
    state: State<'_, AppState>,
    episode_id: String,
    update: crate::comic_visual::VisualUpdate,
) -> IpcResult<crate::comic_visual::VisualState> {
    let model = state.image_store.load().model;
    state
        .with_project(|p| {
            let doc = comic::get(&p.conn, &p.summary.id, &episode_id)?;
            crate::comic_visual::update(&p.conn, &p.root, &p.summary.id, &doc, &model, update)?;
            crate::comic_visual::state(&p.conn, &p.summary.id, &doc, &model)
        })
        .map_err(|error| error.to_string())
}

#[tauri::command]
#[specta::specta]
pub fn comic_visual_reference(
    state: State<'_, AppState>,
    episode_id: String,
    cast_id: String,
) -> IpcResult<String> {
    state
        .with_project(|p| {
            let doc = comic::get(&p.conn, &p.summary.id, &episode_id)?;
            crate::comic_visual::reference_data(&p.conn, &p.root, &p.summary.id, &doc, &cast_id)
        })
        .map_err(|error| error.to_string())
}

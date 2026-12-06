use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use serde::Deserialize;
use serde_json::{json, Value};
use tauri::{Emitter, Manager, State};

use crate::{
    comic,
    comic_agent::Scope,
    domain::*,
    error::{AppError, AppResult, IpcResult},
    state::AppState,
};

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
    enqueue(app, state.inner(), episode_id, panel_id, None, None)
}

fn enqueue(
    app: tauri::AppHandle,
    state: &AppState,
    episode_id: String,
    panel_id: String,
    expected_input: Option<&str>,
    delegation: Option<&Scope>,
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
            if let Some(scope) = delegation {
                scope.verify(p)?;
            }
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
    let create_candidate = delegation.is_none();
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
                        if let Err(error) = comic::finish_render_with_review(
                            &conn,
                            &root,
                            &pid,
                            &rid,
                            &raw,
                            create_candidate,
                        ) {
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
            None,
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
    cancel_render(&state, &render_id, None)
}

fn cancel_render(
    state: &AppState,
    render_id: &str,
    delegated: Option<(&Scope, &str)>,
) -> IpcResult<()> {
    state.with_project(|p| {
        let eid:String=p.conn.query_row("SELECT episode_id FROM comic_render WHERE id=?1 AND project_id=?2",rusqlite::params![render_id,p.summary.id],|r| r.get(0))?;
        if let Some((scope, episode_id)) = delegated {
            scope.verify(p)?;
            if eid != episode_id { return Err(AppError::Message("此画面不属于指定漫画话".into())); }
        }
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
    state
        .with_project(|p| comic::select_available_art(&p.conn, &p.summary.id, None, &[render_id]))
        .map_err(|e| e.to_string())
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
        .with_project(|p| import_art(p, &episode_id, &panel_id, path.as_ref(), true).map(|_| ()))
        .map_err(|e| e.to_string())
}

fn import_art(
    p: &crate::project::LoadedProject,
    episode_id: &str,
    panel_id: &str,
    path: &std::path::Path,
    review: bool,
) -> AppResult<String> {
    if std::fs::metadata(path)?.len() > 32 * 1024 * 1024 {
        return Err(AppError::Message("图片超过 32 MB".into()));
    }
    let raw = std::fs::read(path)?;
    let (rid, _) = comic::start_render(
        &p.conn,
        &p.summary.id,
        episode_id,
        panel_id,
        "author-import",
        None,
    )?;
    comic::begin_render(&p.conn, &rid)?;
    if let Err(error) =
        comic::finish_render_with_review(&p.conn, &p.root, &p.summary.id, &rid, &raw, review)
    {
        p.conn.execute(
            "UPDATE comic_render SET status='failed',error=?2,finished_at=?3 WHERE id=?1",
            rusqlite::params![rid, error.to_string(), crate::now()],
        )?;
        return Err(error);
    }
    Ok(rid)
}

#[derive(Deserialize)]
#[serde(
    tag = "action",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum ManagedAction {
    Sources {
        section: Option<SourceSection>,
        offset: Option<usize>,
    },
    Renders {
        episode_id: String,
        panel_id: Option<String>,
        offset: Option<usize>,
    },
    Visual {
        episode_id: String,
    },
    UpdateVisual {
        episode_id: String,
        update: crate::comic_visual::VisualUpdate,
    },
    Draw {
        episode_id: String,
        panel_id: Option<String>,
        panel_ids: Option<Vec<String>>,
    },
    Wait {
        episode_id: String,
        render_ids: Vec<String>,
    },
    Select {
        episode_id: String,
        render_id: Option<String>,
        render_ids: Option<Vec<String>>,
    },
    Cancel {
        episode_id: String,
        render_id: String,
    },
    Import {
        episode_id: String,
        panel_id: String,
        path: String,
    },
    Export {
        episode_id: String,
        format: String,
    },
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum SourceSection {
    Chapters,
    Characters,
    References,
}

fn render_change(app: &tauri::AppHandle, eid: &str) {
    let _ = app.emit("comic://changed", json!({"episodeId": eid}));
}

fn task_ids(single: Option<String>, batch: Option<Vec<String>>) -> AppResult<Vec<String>> {
    let ids = match (single, batch) {
        (Some(id), None) => vec![id],
        (None, Some(ids)) => ids,
        _ => return Err(AppError::Message("请传单个 ID 或一组 ID".into())),
    };
    if !(1..=16).contains(&ids.len())
        || ids.iter().collect::<std::collections::HashSet<_>>().len() != ids.len()
    {
        return Err(AppError::Message("请指定 1–16 个不重复的 ID".into()));
    }
    Ok(ids)
}

fn result_page<T>(items: Vec<T>, offset: usize, count: usize) -> Value
where
    T: serde::Serialize,
{
    let total = items.len();
    let end = offset.saturating_add(count);
    json!({"total":total,"nextOffset":(end < total).then_some(end),"items":items.into_iter().skip(offset).take(count).collect::<Vec<_>>()})
}

pub(super) async fn managed(
    app: &tauri::AppHandle,
    state: &AppState,
    scope: &Scope,
    args: Value,
    cancel: &AtomicBool,
) -> IpcResult<(Value, String)> {
    let action: ManagedAction =
        serde_json::from_value(args).map_err(|e| format!("漫画制作参数无效：{e}"))?;
    let with_project = |p: &crate::project::LoadedProject| scope.verify(p);
    state
        .with_project(with_project)
        .map_err(|e| e.to_string())?;
    match action {
        ManagedAction::Draw { episode_id, panel_id, panel_ids } => {
            let mut queued = Vec::new();
            let mut failed = Vec::new();
            for panel_id in task_ids(panel_id, panel_ids).map_err(|e| e.to_string())? {
                if cancel.load(Ordering::Relaxed) { break; }
                match enqueue(app.clone(), state, episode_id.clone(), panel_id.clone(), None, Some(scope)) {
                    Ok(rid) => queued.push(json!({"renderId":rid,"panelId":panel_id,"status":"queued"})),
                    Err(error) => failed.push(json!({"panelId":panel_id,"error":error.chars().take(150).collect::<String>()})),
                }
            }
            if queued.is_empty() { return Err(failed.first().and_then(|v| v["error"].as_str()).unwrap_or("绘制未开始").into()); }
            render_change(app, &episode_id);
            Ok((json!({"queued":queued,"failed":failed}), format!("绘制已入队 {} 格 · 未入队 {} 格", queued.len(), failed.len())))
        }
        ManagedAction::Wait { episode_id, render_ids } => {
            if render_ids.is_empty() || render_ids.len() > 16 { return Err("wait 接受 1–16 个画面任务 ID".into()); }
            let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(120);
            loop {
                if cancel.load(Ordering::Relaxed) { return Err("已取消等待；已入队的绘图任务仍可在工坊管理".into()); }
                let jobs = state.with_project(|p| {
                    scope.verify(p)?;
                    let jobs = comic::renders(&p.conn, &scope.project_id, &episode_id)?;
                    render_ids.iter().map(|id| jobs.iter().find(|job| &job.id == id).cloned()
                        .ok_or_else(|| AppError::Message(format!("找不到本话画面任务 {id}")))).collect::<AppResult<Vec<_>>>()
                }).map_err(|e| e.to_string())?;
                let pending = jobs.iter().any(|job| matches!(job.status.as_str(), "queued" | "running"));
                if !pending || tokio::time::Instant::now() >= deadline {
                    let jobs = jobs.iter().map(|job| json!({"renderId":job.id,"panelId":job.panel_id,"status":job.status,"reviewStatus":job.review_status})).collect::<Vec<_>>();
                    return Ok((json!({"pending":pending,"renders":jobs}), if pending { "仍有画面正在绘制" } else { "画面任务已结束" }.into()));
                }
                tokio::time::sleep(std::time::Duration::from_millis(500)).await;
            }
        }
        ManagedAction::Cancel { episode_id, render_id } => {
            cancel_render(state, &render_id, Some((scope, &episode_id)))?;
            render_change(app, &episode_id);
            Ok((json!({"renderId":render_id}), "已请求取消绘图".into()))
        }
        ManagedAction::Export { episode_id, format } => {
            let root = scope.root.clone();
            let pid = scope.project_id.clone();
            state.with_project(|p| {
                scope.verify(p)?;
                comic::get(&p.conn, &pid, &episode_id)?;
                Ok(())
            }).map_err(|e| e.to_string())?;
            let result = tauri::async_runtime::spawn_blocking(move || -> AppResult<Vec<_>> {
                let conn = crate::db::open(&root.join("narrative.sqlite"))?;
                Ok(comic::export(&conn, &root, &pid, &episode_id, &format)?.into_iter().map(|path| {
                    std::path::Path::new(&path).strip_prefix(&root).map(|p| p.to_string_lossy().into_owned()).unwrap_or(path)
                }).collect())
            }).await.map_err(|_| "导出任务意外结束".to_string())?.map_err(|e| e.to_string())?;
            Ok((json!({"fileCount":result.len(),"files":result}), format!("漫画已导出 · {} 个文件",result.len())))
        }
        action => state.with_project(|p| {
            scope.verify(p)?;
            let pid = &scope.project_id;
            let model = state.image_store.load().model;
            Ok(match action {
                ManagedAction::Sources { section, offset } => {
                    let sources = crate::comic_sources::catalog(&p.conn, pid)?;
                    let offset = offset.unwrap_or_default();
                    let result = match section {
                        Some(SourceSection::Chapters) => result_page(sources.chapters.into_iter().map(|c| json!({"id":c.id,"label":c.label})).collect(), offset, 20),
                        Some(SourceSection::Characters) => result_page(sources.characters.into_iter().map(|c| json!({"id":c.id,"name":c.canonical_name})).collect(), offset, 20),
                        Some(SourceSection::References) => result_page(sources.references.into_iter().map(|r| json!({"reference":r.reference,"title":r.title.chars().take(80).collect::<String>()})).collect(), offset, 16),
                        None => json!({"chapters":sources.chapters.len(),"characters":sources.characters.len(),"references":sources.references.len(),"hint":"传 section 与 offset 分页查询"}),
                    };
                    (result, "读取可关联的项目资料".into())
                }
                ManagedAction::Renders { episode_id, panel_id, offset } => {
                    let jobs = comic::renders(&p.conn, pid, &episode_id)?.into_iter()
                        .filter(|job| panel_id.as_ref().is_none_or(|id| &job.panel_id == id))
                        .collect();
                    (result_page(jobs, offset.unwrap_or_default(), 10), "读取画面版本".into())
                }
                ManagedAction::Visual { episode_id } => {
                    let doc = comic::get(&p.conn, pid, &episode_id)?;
                    (serde_json::to_value(crate::comic_visual::state(&p.conn, pid, &doc, &model)?)?, "读取角色视觉档案".into())
                }
                ManagedAction::UpdateVisual { episode_id, mut update } => {
                    let doc = comic::get(&p.conn, pid, &episode_id)?;
                    if let crate::comic_visual::VisualUpdate::ImportReference { path, .. } = &mut update {
                        *path = crate::comic_agent::image_path(&p.root, path)?.to_string_lossy().into_owned();
                    }
                    crate::comic_visual::update(&p.conn, &p.root, pid, &doc, &model, update)?;
                    render_change(app, &episode_id);
                    (json!({"episodeId":episode_id,"updated":true}), "角色视觉设置已保存".into())
                }
                ManagedAction::Select { episode_id, render_id, render_ids } => {
                    let render_ids = task_ids(render_id, render_ids)?;
                    let doc = comic::select_available_art(&p.conn, pid, Some(&episode_id), &render_ids)?;
                    render_change(app, &episode_id);
                    (json!({"episodeId":episode_id,"renderIds":render_ids,"revision":doc.revision}), format!("已选用 {} 格画面", render_ids.len()))
                }
                ManagedAction::Import { episode_id, panel_id, path } => {
                    let path = crate::comic_agent::image_path(&p.root, &path)?;
                    let rid = import_art(p, &episode_id, &panel_id, &path, false)?;
                    render_change(app, &episode_id);
                    (json!({"renderId":rid,"status":"ready"}), "已导入分格画面".into())
                }
                _ => unreachable!("handled outside the project lock"),
            })
        }).map_err(|e| e.to_string()),
    }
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
    if !(1..=crate::comic_storyboard::MAX_APPEND_PAGES).contains(&page_count) {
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
    let pages = crate::comic_storyboard::generate_pages(
        &client,
        storyboard,
        page_count as usize,
        &context,
        &instruction,
        finish_episode,
    )
    .await?;
    doc.pages.extend(pages);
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

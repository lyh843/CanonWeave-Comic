use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::{engine::general_purpose::STANDARD, Engine};
use futures_util::StreamExt;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::json;

use crate::domain::*;
use crate::error::{AppError, AppResult};

const MAX_IMAGE_BYTES: usize = 32 * 1024 * 1024;
pub const PAGE_WIDTH: f64 = 1200.0;
pub const PAGE_HEIGHT: f64 = 1700.0;

fn fail(message: impl Into<String>) -> AppError {
    AppError::Message(message.into())
}
fn id() -> String {
    uuid::Uuid::new_v4().to_string()
}

pub struct ImageStore {
    path: PathBuf,
    key: Mutex<Option<String>>,
}

impl ImageStore {
    pub fn new(dir: &Path) -> Self {
        Self {
            path: dir.join("comic-image.json"),
            key: Mutex::new(None),
        }
    }

    pub fn load(&self) -> ComicImageConfig {
        std::fs::read_to_string(&self.path)
            .ok()
            .and_then(|value| serde_json::from_str(&value).ok())
            .unwrap_or_default()
    }

    fn entry() -> AppResult<keyring::Entry> {
        keyring::Entry::new(
            crate::model::KEYRING_SERVICE,
            crate::model::IMAGE_KEY_ACCOUNT,
        )
        .map_err(|error| crate::model::keyring_failure("访问", error))
    }

    pub fn api_key(&self) -> AppResult<String> {
        let mut key = self.key.lock().map_err(|_| fail("生图密钥缓存锁已损坏"))?;
        if let Some(value) = key.as_ref() {
            return Ok(value.clone());
        }
        let value = match Self::entry()?.get_password() {
            Ok(value) => value,
            Err(keyring::Error::NoEntry) => {
                return Err(fail("请先在模型与 API 中保存生图 API Key"))
            }
            Err(error) => return Err(crate::model::keyring_failure("读取", error)),
        };
        *key = Some(value.clone());
        Ok(value)
    }

    pub fn save(&self, input: &ComicImageConfigInput) -> AppResult<ComicImageConfig> {
        image_url(&input.base_url)?;
        if input.model.trim().is_empty() {
            return Err(fail("请填写生图模型名"));
        }
        if input.supported_sizes.len() > 20 {
            return Err(fail("最多可配置 20 种生图服务支持的尺寸"));
        }
        let mut sizes = Vec::new();
        for size in &input.supported_sizes {
            let (w, h) = image_dimensions(size)
                .ok_or_else(|| fail("图片尺寸应为 64–4096 范围内的宽x高，例如 1536x1024"))?;
            let canonical = format!("{w}x{h}");
            if !sizes.contains(&canonical) {
                sizes.push(canonical);
            }
        }
        let mut config = self.load();
        if let Some(key) = input
            .api_key
            .as_deref()
            .map(str::trim)
            .filter(|key| !key.is_empty())
        {
            Self::entry()?
                .set_password(key)
                .map_err(|error| crate::model::keyring_failure("写入", error))?;
            *self.key.lock().map_err(|_| fail("生图密钥缓存锁已损坏"))? = Some(key.to_string());
            config.has_api_key = true;
        }
        let base_url = input.base_url.trim().trim_end_matches('/');
        let model = input.model.trim();
        if config.base_url != base_url || config.model != model {
            config.size.clear();
        }
        config.base_url = base_url.into();
        config.model = model.into();
        config.supported_sizes = sizes;
        std::fs::create_dir_all(self.path.parent().ok_or_else(|| fail("配置目录无效"))?)?;
        let tmp = self.path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(&config)?)?;
        std::fs::rename(tmp, &self.path)?;
        Ok(config)
    }
}

fn image_dimensions(size: &str) -> Option<(u32, u32)> {
    let (w, h) = size.trim().split_once(['x', 'X', '×', '*'])?;
    let (w, h) = (w.trim().parse::<u32>().ok()?, h.trim().parse::<u32>().ok()?);
    ((64..=4096).contains(&w) && (64..=4096).contains(&h)).then_some((w, h))
}

fn closest_image_size<'a>(sizes: impl Iterator<Item = &'a str>, ratio: f64) -> Option<&'a str> {
    sizes
        .filter_map(|size| {
            let (w, h) = image_dimensions(size)?;
            let aspect_error = ((w as f64 / h as f64) / ratio).ln().abs();
            let area_error = (f64::from(w * h) / (1024.0 * 1024.0)).ln().abs();
            Some((size, aspect_error, area_error))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1).then(a.2.total_cmp(&b.2)))
        .map(|(size, _, _)| size)
}

fn image_request_sizes(config: &ComicImageConfig, ratio: f64) -> Vec<String> {
    if let Some(size) = closest_image_size(config.supported_sizes.iter().map(String::as_str), ratio)
    {
        return vec![size.into()];
    }

    // Aim for about 1 MP at the panel's aspect ratio, within common model bounds.
    // Whole multiples of 64 avoid requesting arbitrary one-pixel increments.
    let stretch = ratio.max(1.0 / ratio).min(8.0);
    let round = |pixels: f64| ((pixels / 64.0).round() as u32) * 64;
    let long = round((1024.0 * stretch.sqrt()).min(2048.0));
    let short = round(f64::from(long) / stretch);
    let (w, h) = if ratio >= 1.0 {
        (long, short)
    } else {
        (short, long)
    };
    let mut sizes = vec![format!("{w}x{h}")];
    let mut fallbacks = [
        ["1024x1024", "1536x1024", "1024x1536"],
        ["1024x1024", "1792x1024", "1024x1792"],
    ]
    .into_iter()
    .filter_map(|presets| closest_image_size(presets.into_iter(), ratio))
    .map(str::to_owned)
    .collect::<Vec<_>>();
    let (w, h) = image_dimensions(&config.size).unwrap_or((1024, 1024));
    fallbacks.push(format!("{w}x{h}"));
    while let Some(size) = closest_image_size(fallbacks.iter().map(String::as_str), ratio) {
        if !sizes.iter().any(|candidate| candidate == size) {
            sizes.push(size.into());
        }
        let selected = size.to_owned();
        fallbacks.retain(|candidate| *candidate != selected);
    }
    sizes
}

pub fn image_url(base: &str) -> AppResult<String> {
    let base = base.trim().trim_end_matches('/');
    let url = reqwest::Url::parse(base).map_err(|_| fail("生图 Base URL 不是有效地址"))?;
    if !["http", "https"].contains(&url.scheme())
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(fail("生图地址必须是无凭据、查询参数和片段的 HTTP(S) 地址"));
    }
    Ok(if base.ends_with("/images/generations") {
        base.into()
    } else {
        format!("{base}/images/generations")
    })
}

pub async fn test_image_service(config: &ComicImageConfig, key: &str) -> ModelTestResult {
    let started = std::time::Instant::now();
    let result = async {
        let endpoint = image_url(&config.base_url)?;
        let base = endpoint
            .strip_suffix("/images/generations")
            .ok_or_else(|| fail("生图地址无效"))?;
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(20))
            .build()
            .map_err(|_| fail("初始化生图连接检查失败"))?;
        let response = client
            .get(format!("{base}/models"))
            .bearer_auth(key)
            .send()
            .await
            .map_err(|_| fail("无法连接生图服务，请检查地址和网络"))?;
        let status = response.status();
        if status.as_u16() == 404 || status.as_u16() == 405 {
            return Err(fail("服务未提供模型列表接口，可保存配置后用单格绘制验证"));
        }
        if !status.is_success() {
            return Err(fail(format!(
                "生图服务返回 HTTP {}，请检查地址与 API Key",
                status.as_u16()
            )));
        }
        let body = limited_body(response, 1024 * 1024).await?;
        let value: serde_json::Value =
            serde_json::from_slice(&body).map_err(|_| fail("生图服务未返回有效的模型列表"))?;
        let models = value["data"]
            .as_array()
            .ok_or_else(|| fail("生图服务未返回有效的模型列表"))?;
        if !models
            .iter()
            .any(|model| model["id"].as_str() == Some(config.model.as_str()))
        {
            return Err(fail(
                "服务可访问，但模型列表中未找到当前生图模型；请核对模型名或用单格绘制验证",
            ));
        }
        Ok("生图服务已连接，模型列表中存在当前模型；尚未执行绘制".to_string())
    }
    .await;
    ModelTestResult {
        ok: result.is_ok(),
        message: result.unwrap_or_else(|e| e.to_string()),
        latency_ms: started.elapsed().as_millis().min(u32::MAX as u128) as u32,
        model: config.model.clone(),
    }
}

pub fn list(conn: &Connection, pid: &str) -> AppResult<Vec<ComicEpisode>> {
    let branch = crate::branches::current(conn, pid)?;
    let mut stmt = conn.prepare("SELECT document FROM comic_episode WHERE project_id=?1 AND branch_id=?2 ORDER BY created_at,id")?;
    let rows = stmt
        .query_map(params![pid, branch], |row| row.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    rows.into_iter()
        .map(|raw| Ok(serde_json::from_str(&raw)?))
        .collect()
}

pub fn get(conn: &Connection, pid: &str, eid: &str) -> AppResult<ComicEpisode> {
    let branch = crate::branches::current(conn, pid)?;
    let raw: String = conn
        .query_row(
            "SELECT document FROM comic_episode WHERE id=?1 AND project_id=?2 AND branch_id=?3",
            params![eid, pid, branch],
            |row| row.get(0),
        )
        .optional()?
        .ok_or_else(|| fail("当前分支中找不到这一话"))?;
    Ok(serde_json::from_str(&raw)?)
}

fn valid_rect(rect: &ComicRect) -> bool {
    [rect.x, rect.y, rect.width, rect.height]
        .iter()
        .all(|n| n.is_finite())
        && rect.x >= 0.0
        && rect.y >= 0.0
        && rect.width >= 0.02
        && rect.height >= 0.02
        && rect.x + rect.width <= 1.000001
        && rect.y + rect.height <= 1.000001
}

pub fn normalize(doc: &mut ComicEpisode) {
    for page in &mut doc.pages {
        if page.id.is_empty() {
            page.id = id();
        }
        for panel in &mut page.panels {
            if panel.id.is_empty() {
                panel.id = id();
            }
            for bubble in &mut panel.bubbles {
                if bubble.id.is_empty() {
                    bubble.id = id();
                }
            }
        }
    }
}

pub fn validate(doc: &ComicEpisode) -> AppResult<()> {
    if doc.title.trim().is_empty() || doc.title.chars().count() > 200 {
        return Err(fail("话标题需为 1–200 字"));
    }
    if !["rtl", "ltr"].contains(&doc.reading_direction.as_str()) {
        return Err(fail("阅读方向必须为 rtl 或 ltr"));
    }
    if serde_json::to_vec(doc)?.len() > 4 * 1024 * 1024 {
        return Err(fail("单话分镜数据超过 4 MB，请拆分为多话"));
    }
    let mut ids = HashSet::new();
    let mut cast = HashSet::new();
    let mut character_sources = HashSet::new();
    let mut references = HashSet::new();
    if doc.references.len() > 12
        || doc
            .references
            .iter()
            .any(|reference| reference.id.trim().is_empty() || !references.insert(reference))
    {
        return Err(fail("本话最多引用 12 条不重复的项目资料"));
    }
    for character in &doc.cast {
        if character.id.is_empty()
            || character.name.trim().is_empty()
            || !cast.insert(character.id.as_str())
        {
            return Err(fail("角色需要唯一 ID 和姓名"));
        }
        if let Some(source) = &character.source_character_id {
            if source.trim().is_empty() || !character_sources.insert(source) {
                return Err(fail("每名项目人物在本话只能关联一份视觉档案"));
            }
        }
    }
    for page in &doc.pages {
        if page.id.is_empty() || !ids.insert(page.id.as_str()) {
            return Err(fail("页面 ID 重复或为空"));
        }
        for panel in &page.panels {
            if panel.id.is_empty() || !ids.insert(panel.id.as_str()) || !valid_rect(&panel.rect) {
                return Err(fail("分格 ID 或位置尺寸无效，分格必须位于页面以内"));
            }
            if ![panel.crop_x, panel.crop_y]
                .iter()
                .all(|v| v.is_finite() && (0.0..=1.0).contains(v))
                || !panel.zoom.is_finite()
                || !(1.0..=4.0).contains(&panel.zoom)
            {
                return Err(fail("裁切位置或缩放无效"));
            }
            if panel
                .cast_ids
                .iter()
                .any(|cid| !cast.contains(cid.as_str()))
            {
                return Err(fail("分镜引用了不存在的角色，请先添加角色视觉档案"));
            }
            for bubble in &panel.bubbles {
                if bubble.id.is_empty()
                    || !ids.insert(bubble.id.as_str())
                    || !valid_rect(&bubble.rect)
                    || !bubble.font_size.is_finite()
                    || !(12.0..=80.0).contains(&bubble.font_size)
                    || ![bubble.tail_x, bubble.tail_y]
                        .iter()
                        .all(|n| n.is_finite() && (0.0..=1.0).contains(n))
                    || !["speech", "thought", "narration", "sfx"].contains(&bubble.kind.as_str())
                {
                    return Err(fail("气泡类型、位置或字号无效"));
                }
            }
        }
    }
    Ok(())
}

pub fn save(conn: &Connection, pid: &str, input: &ComicEpisode) -> AppResult<ComicEpisode> {
    let mut doc = input.clone();
    normalize(&mut doc);
    validate(&doc)?;
    let branch = crate::branches::current(conn, pid)?.ok_or_else(|| fail("项目没有活动分支"))?;
    let ts = crate::now();
    if doc.id.is_empty() {
        doc.id = id();
        doc.revision = 1;
        doc.updated_at = ts.clone();
        // Selected artwork can only be changed through the author's selection command.
        for panel in doc.pages.iter_mut().flat_map(|page| &mut page.panels) {
            panel.selected_render_id = None;
        }
        conn.execute("INSERT INTO comic_episode(id,project_id,branch_id,title,document,revision,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,1,?6,?6)", params![doc.id,pid,branch,doc.title,serde_json::to_string(&doc)?,ts])?;
    } else {
        let current = get(conn, pid, &doc.id)?;
        if current.revision != doc.revision {
            return Err(fail("这一话已被其他操作修改，请重新载入后再保存"));
        }
        for panel in doc.pages.iter_mut().flat_map(|page| &mut page.panels) {
            panel.selected_render_id = current
                .pages
                .iter()
                .flat_map(|p| &p.panels)
                .find(|p| p.id == panel.id)
                .and_then(|p| p.selected_render_id.clone());
        }
        doc.revision += 1;
        doc.updated_at = ts.clone();
        let changed = conn.execute("UPDATE comic_episode SET title=?4,document=?5,revision=?6,updated_at=?7 WHERE id=?1 AND project_id=?2 AND branch_id=?3 AND revision=?8", params![doc.id,pid,branch,doc.title,serde_json::to_string(&doc)?,doc.revision,ts,current.revision])?;
        if changed != 1 {
            return Err(fail("分镜版本已变化，请重新载入"));
        }
    }
    Ok(doc)
}

pub fn panel<'a>(doc: &'a ComicEpisode, panel_id: &str) -> AppResult<&'a ComicPanel> {
    doc.pages
        .iter()
        .flat_map(|page| &page.panels)
        .find(|p| p.id == panel_id)
        .ok_or_else(|| fail("找不到分格"))
}

pub fn panel_hash(doc: &ComicEpisode, panel: &ComicPanel) -> String {
    let cast: Vec<_> = doc
        .cast
        .iter()
        .filter(|c| panel.cast_ids.contains(&c.id))
        // Linking a visual profile to a project character does not change the image prompt.
        .map(|c| json!({"id":c.id,"name":c.name,"appearance":c.appearance,"outfit":c.outfit}))
        .collect();
    crate::hash_text(
        &json!({"style":doc.style,"shot":panel.shot,"description":panel.description,"cast":cast})
            .to_string(),
    )
}

pub fn panel_prompt(doc: &ComicEpisode, panel: &ComicPanel) -> String {
    let cast = doc
        .cast
        .iter()
        .filter(|c| panel.cast_ids.contains(&c.id))
        .map(|c| format!("{}: {}; outfit: {}", c.name, c.appearance, c.outfit))
        .collect::<Vec<_>>()
        .join("\n");
    let ratio = panel_aspect_ratio(panel);
    format!("Comic artwork. Style: {}. Shot: {}. Visual action: {}. Character designs:\n{}\nDraw one coherent panel, not a page or collage. No letters, dialogue, speech bubbles, captions, borders or watermarks. Final panel aspect ratio (width:height): {ratio:.2}:1. Keep faces and story-critical details inside the central area that fits this aspect ratio, with breathing room before the edges. Leave negative space for later lettering. Follow character descriptions consistently.",doc.style,panel.shot,panel.description,cast)
}

fn panel_aspect_ratio(panel: &ComicPanel) -> f64 {
    (panel.rect.width * PAGE_WIDTH) / (panel.rect.height * PAGE_HEIGHT)
}

pub struct PanelDrawing {
    prompt: String,
    ratio: f64,
    reference_root: Option<PathBuf>,
    references: Vec<(String, String)>,
}

pub fn renders(conn: &Connection, pid: &str, eid: &str) -> AppResult<Vec<ComicRender>> {
    get(conn, pid, eid)?;
    let mut stmt = conn.prepare("SELECT r.id,r.episode_id,r.panel_id,r.status,r.input_hash,r.model,r.candidate_id,c.status,r.error,r.created_at FROM comic_render r LEFT JOIN candidate c ON c.id=r.candidate_id WHERE r.project_id=?1 AND r.episode_id=?2 ORDER BY r.created_at DESC,r.id")?;
    let rows = stmt
        .query_map(params![pid, eid], |r| {
            Ok(ComicRender {
                id: r.get(0)?,
                episode_id: r.get(1)?,
                panel_id: r.get(2)?,
                status: r.get(3)?,
                input_hash: r.get(4)?,
                model: r.get(5)?,
                candidate_id: r.get(6)?,
                review_status: r.get(7)?,
                error: r.get(8)?,
                created_at: r.get(9)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

#[derive(serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ComicQueueItem {
    pub page_id: String,
    pub panel_id: String,
    pub location: String,
    pub reason: String,
    pub status: String,
    pub input_hash: String,
    pub trials: Vec<crate::comic_visual::ComicTrialTask>,
}

pub(crate) fn queue_items(
    conn: &Connection,
    pid: &str,
    doc: &ComicEpisode,
    model: &str,
) -> AppResult<Vec<ComicQueueItem>> {
    let jobs = renders(conn, pid, &doc.id)?;
    let mut items = Vec::new();
    for (page_index, page) in doc.pages.iter().enumerate() {
        for (panel_index, panel) in page.panels.iter().enumerate() {
            if let Some(mut item) = queue_item(conn, pid, doc, panel, &jobs, model)? {
                item.page_id.clone_from(&page.id);
                item.location = format!("第 {} 页 · 第 {} 格", page_index + 1, panel_index + 1);
                items.push(item);
            }
        }
    }
    Ok(items)
}

pub(crate) fn queue_item(
    conn: &Connection,
    pid: &str,
    doc: &ComicEpisode,
    panel: &ComicPanel,
    jobs: &[ComicRender],
    model: &str,
) -> AppResult<Option<ComicQueueItem>> {
    let inputs = crate::comic_visual::inputs(conn, pid, doc, panel)?;
    let hash = crate::comic_visual::input_hash(doc, panel, &inputs)?;
    let panel_jobs = jobs.iter().filter(|job| job.panel_id == panel.id);
    let selected = panel_jobs
        .clone()
        .find(|job| Some(&job.id) == panel.selected_render_id.as_ref());
    if selected.is_some_and(|job| job.status == "ready" && job.input_hash == hash) {
        return Ok(None);
    }
    let reason = if let Some(selected) = selected {
        let previous: Option<String> = conn.query_row(
            "SELECT visual_inputs FROM comic_render WHERE id=?1",
            [&selected.id],
            |row| row.get(0),
        )?;
        let current = serde_json::to_value(&inputs)?;
        let previous =
            previous.and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok());
        let mut changes = Vec::new();
        if let Some((before, after)) = previous
            .as_ref()
            .and_then(|value| value["cast"].as_array())
            .zip(current.as_array())
        {
            for entry in after {
                let name = entry["name"].as_str().unwrap_or("角色");
                if let Some(old) = before.iter().find(|old| old["cast_id"] == entry["cast_id"]) {
                    let fields = [
                        ("name", "姓名"),
                        ("appearance", "外貌"),
                        ("outfit", "本话服装"),
                        ("panel_look", "本格造型"),
                        ("reference_hash", "参考图"),
                    ];
                    let changed = fields
                        .iter()
                        .filter(|(field, _)| old[*field] != entry[*field])
                        .map(|(_, label)| *label)
                        .collect::<Vec<_>>();
                    if !changed.is_empty() {
                        changes.push(format!("{name}的{}已变更", changed.join("、")));
                    }
                } else {
                    changes.push(format!("{name}新增出场"));
                }
            }
            for entry in before {
                if !after.iter().any(|new| new["cast_id"] == entry["cast_id"]) {
                    changes.push(format!(
                        "{}已移出本格",
                        entry["name"].as_str().unwrap_or("角色")
                    ));
                }
            }
        }
        if changes.is_empty() {
            "已有选稿 · 分镜或绘制设定已变更".into()
        } else {
            format!("已有选稿 · {}", changes.join("；"))
        }
    } else if panel.selected_render_id.is_some() {
        "已选画面不可用".into()
    } else {
        "尚未选用画面".into()
    };
    let trials = crate::comic_visual::missing_trials(conn, doc, panel, &inputs, model)?;
    let status = if panel_jobs
        .clone()
        .any(|job| matches!(job.status.as_str(), "queued" | "running"))
    {
        "running"
    } else if panel_jobs.clone().any(|job| {
        job.status == "ready"
            && job.input_hash == hash
            && job.review_status.as_deref() != Some("rejected")
    }) {
        "review"
    } else if panel.description.trim().is_empty() {
        "description"
    } else if !trials.is_empty() {
        "trial"
    } else {
        "ready"
    };
    Ok(Some(ComicQueueItem {
        page_id: String::new(),
        panel_id: panel.id.clone(),
        location: String::new(),
        reason,
        status: status.into(),
        input_hash: crate::hash_text(&serde_json::to_string(&(hash, model))?),
        trials,
    }))
}

pub fn recover_jobs(conn: &Connection, pid: &str, active: &[String]) -> AppResult<()> {
    let mut stmt = conn.prepare(
        "SELECT id FROM comic_render WHERE project_id=?1 AND status IN ('queued','running')",
    )?;
    let jobs = stmt
        .query_map([pid], |row| row.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    for job in jobs {
        if !active.contains(&format!("comic:{job}")) {
            conn.execute("UPDATE comic_render SET status='interrupted',error='应用在任务完成前退出，请重新绘制',finished_at=?2 WHERE id=?1 AND status IN ('queued','running')",params![job,crate::now()])?;
        }
    }
    Ok(())
}

pub fn start_render(
    conn: &Connection,
    pid: &str,
    eid: &str,
    panel_id: &str,
    model: &str,
    reference_root: Option<&Path>,
) -> AppResult<(String, PanelDrawing)> {
    let doc = get(conn, pid, eid)?;
    let panel = panel(&doc, panel_id)?;
    if panel.description.trim().is_empty() {
        return Err(fail("请先填写画面描述"));
    }
    let running: bool = conn.query_row("SELECT EXISTS(SELECT 1 FROM comic_render WHERE episode_id=?1 AND panel_id=?2 AND status IN ('queued','running'))", params![eid,panel_id], |r| r.get(0))?;
    if running {
        return Err(fail("这一格正在生成，请等待或取消当前任务"));
    }
    let inputs = crate::comic_visual::inputs(conn, pid, &doc, panel)?;
    let hash = crate::comic_visual::input_hash(&doc, panel, &inputs)?;
    let mut effective = doc.clone();
    for input in &inputs {
        if let Some(cast) = effective
            .cast
            .iter_mut()
            .find(|cast| cast.id == input.cast_id)
        {
            cast.appearance.clone_from(&input.appearance);
            if !input.panel_look.is_empty() {
                cast.outfit.push_str(&format!(
                    "; panel-specific costume/state (overrides any conflicting outfit): {}",
                    input.panel_look
                ));
            }
        }
    }
    let mut prompt = panel_prompt(&effective, panel);
    let mut references = Vec::new();
    if reference_root.is_some() {
        for input in &inputs {
            if let (Some(path), Some(hash)) = (&input.reference_path, &input.reference_hash) {
                if references.len() == 16 {
                    return Err(fail("每格最多支持 16 张角色参考图"));
                }
                references.push((path.clone(), hash.clone()));
                prompt.push_str(&format!("\nReference image {} depicts {}. Preserve this character's identity and distinguishing features; follow the requested costume, scene, pose and panel composition.", references.len(), input.name));
            }
        }
    }
    let rid = id();
    conn.execute(
        "INSERT INTO comic_render(id,project_id,episode_id,panel_id,status,input_hash,prompt,model,created_at,visual_inputs)
         VALUES(?1,?2,?3,?4,'queued',?5,?6,?7,?8,?9)",
        params![rid, pid, eid, panel_id, hash, prompt, model, crate::now(), serde_json::to_string(&json!({"cast": inputs, "references": references}))?],
    )?;
    Ok((
        rid,
        PanelDrawing {
            prompt,
            ratio: panel_aspect_ratio(panel),
            reference_root: reference_root.map(Path::to_path_buf),
            references,
        },
    ))
}

pub fn begin_render(conn: &Connection, rid: &str) -> AppResult<bool> {
    Ok(conn.execute(
        "UPDATE comic_render SET status='running' WHERE id=?1 AND status='queued'",
        [rid],
    )? == 1)
}

pub fn asset_path(root: &Path, relative: &str) -> AppResult<PathBuf> {
    let path = Path::new(relative);
    if !relative.starts_with("assets/comic/")
        || path
            .components()
            .any(|p| !matches!(p, Component::Normal(_)))
    {
        return Err(fail("漫画素材路径无效"));
    }
    let resolved = root.join(path).canonicalize()?;
    if !resolved.starts_with(root.canonicalize()?) {
        return Err(fail("漫画素材不在项目目录内"));
    }
    Ok(resolved)
}

pub(super) fn store_image(
    root: &Path,
    raw: &[u8],
    max_edge: Option<u32>,
) -> AppResult<(String, String, u32, u32)> {
    if raw.len() > MAX_IMAGE_BYTES {
        return Err(fail("图片超过 32 MB"));
    }
    let mut reader = image::ImageReader::new(std::io::Cursor::new(raw))
        .with_guessed_format()
        .map_err(|_| fail("无法识别图片格式"))?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    reader.limits(limits);
    let image = reader
        .decode()
        .map_err(|_| fail("图片解码失败或尺寸超过 4096 像素"))?;
    let image = match max_edge {
        Some(edge) if image.width().max(image.height()) > edge => image.thumbnail(edge, edge),
        _ => image,
    };
    let directory = root.join("assets/comic");
    std::fs::create_dir_all(&directory)?;
    if !directory.canonicalize()?.starts_with(root.canonicalize()?) {
        return Err(fail("素材目录不在项目中"));
    }
    let filename = format!("{}.png", id());
    let target = directory.join(&filename);
    let tmp = directory.join(format!("{filename}.tmp"));
    image
        .save_with_format(&tmp, image::ImageFormat::Png)
        .map_err(|_| fail("保存漫画图片失败"))?;
    std::fs::rename(tmp, &target)?;
    let relative = format!("assets/comic/{filename}");
    let hash = crate::hash_text(&STANDARD.encode(std::fs::read(&target)?));
    Ok((relative, hash, image.width(), image.height()))
}

pub fn finish_render(
    conn: &Connection,
    root: &Path,
    pid: &str,
    rid: &str,
    raw: &[u8],
) -> AppResult<()> {
    let (relative, hash, width, height) = store_image(root, raw, None)?;
    let tx = conn.unchecked_transaction()?;
    let (eid, panel_id, status): (String, String, String) = tx.query_row(
        "SELECT episode_id,panel_id,status FROM comic_render WHERE id=?1 AND project_id=?2",
        params![rid, pid],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    if status != "running" {
        let _ = std::fs::remove_file(root.join(&relative));
        return Ok(());
    }
    let candidate = crate::candidates::insert(
        &tx,
        pid,
        "comic_art",
        json!({"episodeId":eid,"panelId":panel_id,"renderId":rid}),
        Some("comic:image-generation"),
        None,
        0.8,
    )?;
    tx.execute("UPDATE comic_render SET status='ready',asset_path=?2,asset_hash=?3,candidate_id=?4,finished_at=?5,pixel_width=?6,pixel_height=?7 WHERE id=?1", params![rid,relative,hash,candidate.id,crate::now(),width,height])?;
    tx.commit()?;
    Ok(())
}

pub fn select_art(conn: &Connection, pid: &str, rid: &str) -> AppResult<String> {
    let (eid,panel_id,hash,status): (String,String,String,String) = conn.query_row("SELECT episode_id,panel_id,input_hash,status FROM comic_render WHERE id=?1 AND project_id=?2",params![rid,pid],|r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?)))?;
    let mut doc = get(conn, pid, &eid)?;
    let current_panel = panel(&doc, &panel_id)?;
    let inputs = crate::comic_visual::inputs(conn, pid, &doc, current_panel)?;
    if status != "ready" || crate::comic_visual::input_hash(&doc, current_panel, &inputs)? != hash {
        return Err(fail("画面尚未完成或分镜/角色设定已变化，请重新生成"));
    }
    let previous = doc.revision;
    let panel = doc
        .pages
        .iter_mut()
        .flat_map(|p| &mut p.panels)
        .find(|p| p.id == panel_id)
        .ok_or_else(|| fail("分格已被删除"))?;
    panel.selected_render_id = Some(rid.into());
    doc.revision += 1;
    doc.updated_at = crate::now();
    let changed = conn.execute("UPDATE comic_episode SET document=?3,revision=?4,updated_at=?5 WHERE id=?1 AND project_id=?2 AND revision=?6", params![eid,pid,serde_json::to_string(&doc)?,doc.revision,doc.updated_at,previous])?;
    if changed != 1 {
        return Err(fail("选稿时分镜已变化，请重新载入"));
    }
    Ok(eid)
}

pub fn apply_storyboard(
    conn: &Connection,
    pid: &str,
    payload: &serde_json::Value,
) -> AppResult<String> {
    let doc: ComicEpisode = serde_json::from_value(payload.clone())?;
    Ok(save(conn, pid, &doc)?.id)
}

pub fn propose_storyboard(
    conn: &Connection,
    pid: &str,
    doc: &ComicEpisode,
) -> AppResult<Candidate> {
    validate(doc)?;
    let current = get(conn, pid, &doc.id)?;
    if current.revision != doc.revision {
        return Err(fail("生成期间分镜已修改，请重新生成候选"));
    }
    crate::candidates::insert(
        conn,
        pid,
        "comic_storyboard",
        serde_json::to_value(doc)?,
        Some("comic:storyboard-generation"),
        None,
        0.8,
    )
}

async fn limited_body(response: reqwest::Response, limit: usize) -> AppResult<Vec<u8>> {
    if response
        .content_length()
        .is_some_and(|len| len > limit as u64)
    {
        return Err(fail("模型响应过大"));
    }
    let mut stream = response.bytes_stream();
    let mut data = Vec::new();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|_| fail("读取图片响应失败"))?;
        if data.len() + chunk.len() > limit {
            return Err(fail("模型响应过大"));
        }
        data.extend_from_slice(&chunk);
    }
    Ok(data)
}

pub async fn generate_image(
    config: &ComicImageConfig,
    key: &str,
    drawing: &PanelDrawing,
    cancel: Arc<AtomicBool>,
) -> AppResult<Vec<u8>> {
    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(20))
        .timeout(Duration::from_secs(240))
        .build()
        .map_err(|_| fail("初始化生图客户端失败"))?;
    let url = image_url(&config.base_url)?;
    let using_references = !drawing.references.is_empty();
    let url = if using_references {
        format!("{}/edits", url.trim_end_matches("/generations"))
    } else {
        url
    };
    let mut reference_payload = Vec::new();
    if let Some(root) = &drawing.reference_root {
        let mut total_size = 0;
        for (path, hash) in &drawing.references {
            let url = crate::comic_visual::read_reference(root, path, hash)?;
            total_size += url.len();
            if total_size > MAX_IMAGE_BYTES {
                return Err(fail("本格参考图合计超过 32 MB"));
            }
            reference_payload.push(json!({"image_url": url}));
        }
    }
    let request = async {
        let sizes = image_request_sizes(config, drawing.ratio);
        let mut sizes = sizes.iter();
        let mut size = sizes.next().expect("at least one request size");
        let mut retries = 0u64;
        loop {
            let mut payload =
                json!({"model":config.model,"prompt":drawing.prompt,"n":1,"size":size});
            if using_references {
                payload["images"] = json!(reference_payload);
            }
            let result = client
                .post(&url)
                .bearer_auth(key)
                .json(&payload)
                .send()
                .await;
            let response = match result {
                Ok(response) => response,
                Err(_) if retries < 2 => {
                    retries += 1;
                    tokio::time::sleep(Duration::from_secs(2 * retries)).await;
                    continue;
                }
                Err(_) => return Err(fail("生图请求失败，请检查网络和生图地址后重试")),
            };
            let status = response.status();
            if (status.as_u16() == 429 || status.is_server_error()) && retries < 2 {
                retries += 1;
                tokio::time::sleep(Duration::from_secs(2 * retries)).await;
                continue;
            }
            if !status.is_success() {
                if matches!(status.as_u16(), 400 | 422)
                    && limited_body(response, 16 * 1024)
                        .await
                        .is_ok_and(|body| image_size_rejected(&body))
                {
                    if let Some(fallback) = sizes.next() {
                        size = fallback;
                        continue;
                    }
                    return Err(fail(format!(
                        "生图服务不支持请求的尺寸 {size}，请在生图设置中填写服务支持的尺寸"
                    )));
                }
                if using_references {
                    return Err(fail(format!("参考图接口返回 HTTP {}，请检查模型是否支持 JSON /images/edits，或在角色面板切换为文字档案模式", status.as_u16())));
                }
                return Err(fail(format!(
                    "生图接口返回 HTTP {}，请检查模型名、额度和密钥",
                    status.as_u16()
                )));
            }
            let body = limited_body(response, MAX_IMAGE_BYTES * 2).await?;
            let value: serde_json::Value =
                serde_json::from_slice(&body).map_err(|_| fail("生图接口没有返回有效 JSON"))?;
            let item = &value["data"][0];
            if let Some(encoded) = item["b64_json"].as_str() {
                let bytes = STANDARD
                    .decode(encoded)
                    .map_err(|_| fail("生图接口返回的 Base64 图片无效"))?;
                if bytes.len() > MAX_IMAGE_BYTES {
                    return Err(fail("图片超过 32 MB"));
                }
                return Ok(bytes);
            }
            if let Some(url) = item["url"].as_str() {
                let url = reqwest::Url::parse(url).map_err(|_| fail("接口返回的图片地址无效"))?;
                if !["http", "https"].contains(&url.scheme())
                    || !url.username().is_empty()
                    || url.password().is_some()
                {
                    return Err(fail("接口返回的图片地址无效"));
                }
                let response = client
                    .get(url)
                    .send()
                    .await
                    .map_err(|_| fail("下载生成图片失败，请重试"))?;
                if !response.status().is_success() {
                    return Err(fail("生成图片下载失败，请重试"));
                }
                return limited_body(response, MAX_IMAGE_BYTES).await;
            }
            return Err(fail("生图接口响应中缺少 data[0].url 或 b64_json"));
        }
    };
    tokio::select! {
        result = request => result,
        _ = async { while !cancel.load(Ordering::Relaxed) { tokio::time::sleep(Duration::from_millis(100)).await; } } => Err(fail("已取消")),
    }
}

fn image_size_rejected(body: &[u8]) -> bool {
    let value = serde_json::from_slice::<serde_json::Value>(body).unwrap_or_default();
    let error = value.get("error").unwrap_or(&value);
    if matches!(error["param"].as_str(), Some("size" | "width" | "height"))
        || matches!(
            error["code"].as_str(),
            Some("invalid_size" | "unsupported_size")
        )
    {
        return true;
    }
    let raw = String::from_utf8_lossy(body);
    let message = error["message"].as_str().unwrap_or(&raw).to_lowercase();
    let words: Vec<_> = message.split(|c: char| !c.is_ascii_alphabetic()).collect();
    (words
        .iter()
        .any(|word| matches!(*word, "size" | "dimensions" | "resolution"))
        || message.contains("aspect ratio"))
        && (words
            .iter()
            .any(|word| matches!(*word, "invalid" | "unsupported" | "allowed"))
            || message.contains("must be")
            || message.contains("not supported"))
}

fn xml(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn bubble_lines(bubble: &ComicBubble) -> Vec<String> {
    let unit = if bubble.vertical {
        bubble.rect.height * PAGE_HEIGHT
    } else {
        bubble.rect.width * PAGE_WIDTH
    };
    let inset = if ["speech", "thought"].contains(&bubble.kind.as_str()) {
        0.72
    } else {
        1.0
    };
    let capacity = ((unit * inset - 24.0)
        / (bubble.font_size * if bubble.vertical { 1.2 } else { 1.0 }))
    .floor()
    .max(1.0) as usize;
    let mut lines = Vec::new();
    for paragraph in bubble.text.split('\n') {
        let chars: Vec<_> = paragraph.chars().collect();
        if chars.is_empty() {
            lines.push(String::new());
        }
        for chunk in chars.chunks(capacity) {
            lines.push(chunk.iter().collect());
        }
    }
    lines
}

pub fn checks(conn: &Connection, pid: &str, doc: &ComicEpisode) -> AppResult<Vec<ComicCheck>> {
    let mut result = Vec::new();
    let mut add = |severity: &str, page: &ComicPage, panel: &ComicPanel, message: String| {
        result.push(ComicCheck {
            severity: severity.into(),
            page_id: page.id.clone(),
            panel_id: panel.id.clone(),
            message,
        })
    };
    for page in &doc.pages {
        for (index, panel) in page.panels.iter().enumerate() {
            if panel.description.trim().is_empty() {
                add("error", page, panel, "缺少画面描述".into());
            }
            if let Some(rid) = &panel.selected_render_id {
                let hash: Option<String> = conn.query_row("SELECT input_hash FROM comic_render WHERE id=?1 AND project_id=?2 AND episode_id=?3 AND panel_id=?4 AND status='ready'",params![rid,pid,doc.id,panel.id],|r| r.get(0)).optional()?;
                let inputs = crate::comic_visual::inputs(conn, pid, doc, panel)?;
                let current_hash = crate::comic_visual::input_hash(doc, panel, &inputs)?;
                if hash.as_deref() != Some(current_hash.as_str()) {
                    add(
                        "error",
                        page,
                        panel,
                        "已选画面与当前分镜或角色设定不一致，需重新绘制".into(),
                    );
                }
            } else {
                add("error", page, panel, "尚未选用画面".into());
            }
            for other in page.panels.iter().skip(index + 1) {
                let a = &panel.rect;
                let b = &other.rect;
                if a.x < b.x + b.width - 0.001
                    && b.x < a.x + a.width - 0.001
                    && a.y < b.y + b.height - 0.001
                    && b.y < a.y + a.height - 0.001
                {
                    add("warning", page, panel, "分格与其他格重叠".into());
                }
            }
            for bubble in &panel.bubbles {
                let lines = bubble_lines(bubble);
                let inset = if ["speech", "thought"].contains(&bubble.kind.as_str()) {
                    0.72
                } else {
                    1.0
                };
                let available = (if bubble.vertical {
                    bubble.rect.width * PAGE_WIDTH
                } else {
                    bubble.rect.height * PAGE_HEIGHT
                }) * inset;
                if lines.len() as f64 * bubble.font_size * 1.25 + 24.0 > available {
                    add(
                        "error",
                        page,
                        panel,
                        format!(
                            "气泡文字溢出：{}",
                            bubble.text.chars().take(12).collect::<String>()
                        ),
                    );
                }
                if !bubble.speaker.is_empty() && !doc.cast.iter().any(|c| c.name == bubble.speaker)
                {
                    add(
                        "warning",
                        page,
                        panel,
                        format!("说话人“{}”不在角色视觉档案中", bubble.speaker),
                    );
                }
            }
        }
    }
    for page in &doc.pages {
        if page.panels.is_empty() {
            result.push(ComicCheck {
                severity: "error".into(),
                page_id: page.id.clone(),
                panel_id: String::new(),
                message: "页面没有分格".into(),
            });
        }
    }
    Ok(result)
}

pub fn asset_data(conn: &Connection, root: &Path, pid: &str, rid: &str) -> AppResult<String> {
    let relative: String = conn
        .query_row(
            "SELECT asset_path FROM comic_render WHERE id=?1 AND project_id=?2 AND status='ready'",
            params![rid, pid],
            |r| r.get(0),
        )
        .optional()?
        .ok_or_else(|| fail("画面尚未就绪"))?;
    let path = asset_path(root, &relative)?;
    if std::fs::metadata(&path)?.len() > MAX_IMAGE_BYTES as u64 {
        return Err(fail("图片过大"));
    }
    Ok(format!(
        "data:image/png;base64,{}",
        STANDARD.encode(std::fs::read(path)?)
    ))
}

pub fn page_svg(
    conn: &Connection,
    root: &Path,
    pid: &str,
    doc: &ComicEpisode,
    page_id: &str,
) -> AppResult<String> {
    Ok(build_page_svg(conn, root, pid, doc, page_id)?.svg)
}

// Use the same font stack in the WebView and resvg. On systems without Arial or
// Times New Roman, resvg may drop text using only a generic family before it
// gets a chance to look for a font containing the missing glyphs.
const LETTERING_FAMILIES: &str = "Noto Sans CJK SC, Noto Sans SC, Source Han Sans SC, Microsoft YaHei, PingFang SC, Hiragino Sans GB, WenQuanYi Zen Hei, SimHei, Arial Unicode MS, sans-serif";

struct ComicPageSvg {
    svg: String,
    lettering_runs: usize,
}

fn push_lettering(page: &mut ComicPageSvg, x: f64, y: f64, size: f64, text: &str) {
    if text.trim().is_empty() {
        return;
    }
    let run = page.lettering_runs;
    page.lettering_runs += 1;
    page.svg.push_str(&format!(
        r#"<text id="lettering-{run}" x="{x}" y="{y}" text-anchor="middle" dominant-baseline="central" font-family="{LETTERING_FAMILIES}" font-size="{size}" fill="black">{}</text>"#,
        xml(text),
    ));
}

fn build_page_svg(
    conn: &Connection,
    root: &Path,
    pid: &str,
    doc: &ComicEpisode,
    page_id: &str,
) -> AppResult<ComicPageSvg> {
    validate(doc)?;
    let page = doc
        .pages
        .iter()
        .find(|p| p.id == page_id)
        .ok_or_else(|| fail("找不到页面"))?;
    let mut output = ComicPageSvg {
        svg: r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="1200" height="1700" viewBox="0 0 1200 1700"><rect width="1200" height="1700" fill="white"/>"#.into(),
        lettering_runs: 0,
    };
    let svg = &mut output.svg;
    for (index, panel) in page.panels.iter().enumerate() {
        let r = &panel.rect;
        let (x, y, w, h) = (
            r.x * PAGE_WIDTH,
            r.y * PAGE_HEIGHT,
            r.width * PAGE_WIDTH,
            r.height * PAGE_HEIGHT,
        );
        svg.push_str(&format!(r##"<defs><clipPath id="p{index}"><rect x="{x}" y="{y}" width="{w}" height="{h}"/></clipPath></defs><rect x="{x}" y="{y}" width="{w}" height="{h}" fill="#f1f3f5"/>"##));
        if let Some(rid) = &panel.selected_render_id {
            // A preview document may edit layout, but cannot borrow artwork from another episode/panel.
            let dimensions:Option<(f64,f64)>=conn.query_row("SELECT pixel_width,pixel_height FROM comic_render WHERE id=?1 AND project_id=?2 AND episode_id=?3 AND panel_id=?4 AND status='ready'",params![rid,pid,doc.id,panel.id],|r| Ok((r.get::<_,u32>(0)? as f64,r.get::<_,u32>(1)? as f64))).optional()?;
            let (iw, ih) = dimensions.ok_or_else(|| fail("画面不属于当前分格"))?;
            let data = asset_data(conn, root, pid, rid)?;
            let scale = (w / iw).max(h / ih) * panel.zoom;
            let (dw, dh) = (iw * scale, ih * scale);
            let (dx, dy) = (x + (w - dw) * panel.crop_x, y + (h - dh) * panel.crop_y);
            svg.push_str(&format!(r#"<image x="{dx}" y="{dy}" width="{dw}" height="{dh}" clip-path="url(#p{index})" xlink:href="{data}"/>"#));
        } else {
            svg.push_str(&format!(r##"<text x="{}" y="{}" font-family="sans-serif" font-size="30" fill="#929ba5">{}</text>"##,x+20.0,y+45.0,index+1));
        }
        svg.push_str(&format!(r#"<rect x="{x}" y="{y}" width="{w}" height="{h}" fill="none" stroke="black" stroke-width="4"/>"#));
    }
    for panel in &page.panels {
        for bubble in &panel.bubbles {
            let r = &bubble.rect;
            let (x, y, w, h) = (
                r.x * PAGE_WIDTH,
                r.y * PAGE_HEIGHT,
                r.width * PAGE_WIDTH,
                r.height * PAGE_HEIGHT,
            );
            let cx = x + w / 2.0;
            let cy = y + h / 2.0;
            if bubble.kind == "speech" {
                output.svg.push_str(&format!(r#"<path d="M {} {} L {} {} L {} {} Z" fill="white" stroke="black" stroke-width="2"/>"#,cx-12.0,cy,bubble.tail_x*PAGE_WIDTH,bubble.tail_y*PAGE_HEIGHT,cx+12.0,cy));
            }
            if bubble.kind == "narration" {
                output.svg.push_str(&format!(r#"<rect x="{x}" y="{y}" width="{w}" height="{h}" fill="white" stroke="black" stroke-width="2"/>"#));
            } else if bubble.kind != "sfx" {
                output.svg.push_str(&format!(r#"<ellipse cx="{cx}" cy="{cy}" rx="{}" ry="{}" fill="white" stroke="black" stroke-width="2" {}/ >"#,w/2.0,h/2.0,if bubble.kind=="thought" {r#"stroke-dasharray="5 4""#} else {""}).replace("/ >","/>"));
            }
            let lines = bubble_lines(bubble);
            let size = bubble.font_size;
            if bubble.vertical {
                let start = cx + (lines.len().saturating_sub(1)) as f64 * size * 1.25 / 2.0;
                for (col, line) in lines.iter().enumerate() {
                    let start_y =
                        cy - (line.chars().count().saturating_sub(1)) as f64 * size * 1.2 / 2.0;
                    for (row, ch) in line.chars().enumerate() {
                        push_lettering(
                            &mut output,
                            start - col as f64 * size * 1.25,
                            start_y + row as f64 * size * 1.2,
                            size,
                            ch.encode_utf8(&mut [0; 4]),
                        );
                    }
                }
            } else {
                let start = cy - (lines.len().saturating_sub(1)) as f64 * size * 1.25 / 2.0;
                for (row, line) in lines.iter().enumerate() {
                    push_lettering(
                        &mut output,
                        cx,
                        start + row as f64 * size * 1.25,
                        size,
                        line,
                    );
                }
            }
        }
    }
    output.svg.push_str("</svg>");
    Ok(output)
}

fn raster_options() -> resvg::usvg::Options<'static> {
    use resvg::usvg::fontdb::{Family, Query};

    let mut options = resvg::usvg::Options::default();
    let fonts = options.fontdb_mut();
    fonts.load_system_fonts();
    // Give unlisted system fonts a chance to act as the base for glyph fallback
    // when fontdb's default sans-serif family is not actually installed.
    let exists = |family| {
        fonts
            .query(&Query {
                families: &[family],
                ..Query::default()
            })
            .is_some()
    };
    if !exists(Family::SansSerif) {
        let family = ["DejaVu Sans", "Liberation Sans", "Noto Sans"]
            .into_iter()
            .find(|name| exists(Family::Name(name)))
            .map(str::to_owned)
            .or_else(|| {
                fonts
                    .faces()
                    .find_map(|face| face.families.first().map(|(name, _)| name.clone()))
            });
        if let Some(family) = family {
            fonts.set_sans_serif_family(family);
        }
    }
    options
}

fn raster(
    page: &ComicPageSvg,
    options: &resvg::usvg::Options<'_>,
) -> AppResult<resvg::tiny_skia::Pixmap> {
    use resvg::usvg::Node;
    let tree =
        resvg::usvg::Tree::from_str(&page.svg, options).map_err(|_| fail("解析漫画排版失败"))?;
    for run in 0..page.lettering_runs {
        if let Some(Node::Text(text)) = tree.node_by_id(&format!("lettering-{run}")) {
            if !text.flattened().children().is_empty()
                && text
                    .layouted()
                    .iter()
                    .flat_map(|span| &span.positioned_glyphs)
                    .all(|glyph| glyph.id.0 != 0)
            {
                continue;
            }
        }
        return Err(fail(
            "系统字体无法渲染部分气泡文字。请安装支持该文字的字体（中文可用 Noto Sans CJK SC）后重新导出",
        ));
    }
    let mut pixmap = resvg::tiny_skia::Pixmap::new(PAGE_WIDTH as u32, PAGE_HEIGHT as u32)
        .ok_or_else(|| fail("无法分配漫画画布"))?;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::default(),
        &mut pixmap.as_mut(),
    );
    Ok(pixmap)
}

pub fn export(
    conn: &Connection,
    root: &Path,
    pid: &str,
    eid: &str,
    format: &str,
) -> AppResult<Vec<String>> {
    if !["png", "pdf"].contains(&format) {
        return Err(fail("导出格式必须是 png 或 pdf"));
    }
    let doc = get(conn, pid, eid)?;
    if doc.pages.is_empty() {
        return Err(fail("这一话还没有页面"));
    }
    if checks(conn, pid, &doc)?
        .iter()
        .any(|check| check.severity == "error")
    {
        return Err(fail("请先处理成页检查中的错误：缺图、过期画面或文字溢出"));
    }
    let directory = root.join("exports").join(format!("comic-{}", id()));
    std::fs::create_dir_all(&directory)?;
    if !directory.canonicalize()?.starts_with(root.canonicalize()?) {
        return Err(fail("导出目录不在项目中"));
    }
    let mut paths = Vec::new();
    let mut pdf = pdf_writer::Pdf::new();
    let catalog = pdf_writer::Ref::new(1);
    let pages_ref = pdf_writer::Ref::new(2);
    let page_refs: Vec<_> = (0..doc.pages.len())
        .map(|i| pdf_writer::Ref::new(3 + i as i32 * 3))
        .collect();
    if format == "pdf" {
        pdf.catalog(catalog).pages(pages_ref);
        pdf.pages(pages_ref)
            .kids(page_refs.iter().copied())
            .count(doc.pages.len() as i32);
    }
    let options = raster_options();
    for (index, page) in doc.pages.iter().enumerate() {
        let pixmap = raster(&build_page_svg(conn, root, pid, &doc, &page.id)?, &options)
            .map_err(|error| fail(format!("第 {} 页：{error}", index + 1)))?;
        if format == "png" {
            let path = directory.join(format!("page-{:03}.png", index + 1));
            pixmap
                .save_png(&path)
                .map_err(|_| fail("写入漫画 PNG 失败"))?;
            paths.push(path.to_string_lossy().into_owned());
        } else {
            use pdf_writer::{Content, Name, Rect, Ref};
            let page_ref = page_refs[index];
            let image_ref = Ref::new(page_ref.get() + 1);
            let content_ref = Ref::new(page_ref.get() + 2);
            {
                let mut p = pdf.page(page_ref);
                p.parent(pages_ref)
                    .media_box(Rect::new(0.0, 0.0, 600.0, 850.0))
                    .contents(content_ref);
                p.resources().x_objects().pair(Name(b"Artwork"), image_ref);
            }
            let rgb: Vec<u8> = pixmap
                .data()
                .chunks_exact(4)
                .flat_map(|p| [p[0], p[1], p[2]])
                .collect();
            {
                let mut image = pdf.image_xobject(image_ref, &rgb);
                image
                    .width(PAGE_WIDTH as i32)
                    .height(PAGE_HEIGHT as i32)
                    .bits_per_component(8);
                image.color_space().device_rgb();
            }
            let mut content = Content::new();
            content
                .save_state()
                .transform([600.0, 0.0, 0.0, 850.0, 0.0, 0.0])
                .x_object(Name(b"Artwork"))
                .restore_state();
            pdf.stream(content_ref, &content.finish());
        }
    }
    if format == "pdf" {
        let path = directory.join("comic.pdf");
        std::fs::write(&path, pdf.finish())?;
        paths.push(path.to_string_lossy().into_owned());
    }
    conn.execute("INSERT INTO audit_log(id,project_id,action,subject,detail,created_at) VALUES(?1,?2,'comic_export',?3,?4,?5)",params![id(),pid,eid,json!({"revision":doc.revision,"format":format}).to_string(),crate::now()])?;
    Ok(paths)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn document() -> ComicEpisode {
        ComicEpisode {
            id: String::new(),
            title: "第一话".into(),
            script: "雨夜来信".into(),
            style: "黑白漫画".into(),
            reading_direction: "rtl".into(),
            outline_id: None,
            references: vec![],
            cast: vec![],
            pages: vec![ComicPage {
                id: id(),
                title: "第一页".into(),
                hook: String::new(),
                panels: vec![ComicPanel {
                    id: id(),
                    purpose: "建立场景".into(),
                    shot: "wide".into(),
                    description: "雨夜的车站".into(),
                    cast_ids: vec![],
                    rect: ComicRect {
                        x: 0.04,
                        y: 0.04,
                        width: 0.92,
                        height: 0.9,
                    },
                    crop_x: 0.5,
                    crop_y: 0.5,
                    zoom: 1.0,
                    bubbles: vec![],
                    selected_render_id: None,
                }],
            }],
            revision: 0,
            updated_at: String::new(),
        }
    }

    #[test]
    fn image_sizes_use_page_geometry_and_choose_supported_aspects() {
        let mut doc = document();
        let panel = &mut doc.pages[0].panels[0];
        panel.rect.width = 0.8;
        panel.rect.height = 0.8;
        let mut config = ComicImageConfig::default();
        let portrait = panel_aspect_ratio(panel);
        assert_eq!(image_request_sizes(&config, portrait)[0], "832x1216");
        panel.rect.height = 0.25;
        let wide = panel_aspect_ratio(panel);
        assert_eq!(image_request_sizes(&config, wide)[0], "1536x704");
        assert_eq!(image_request_sizes(&config, 1.0)[0], "1024x1024");
        assert_eq!(image_request_sizes(&config, 100.0)[0], "2048x256");
        config.supported_sizes = vec!["1024x1024".into(), "1536x1024".into(), "1024x1536".into()];
        assert_eq!(image_request_sizes(&config, wide), ["1536x1024"]);
        assert_eq!(image_request_sizes(&config, portrait), ["1024x1536"]);
    }

    fn lettering_test_page() -> ComicPageSvg {
        let mut page = ComicPageSvg {
            svg: r#"<svg xmlns="http://www.w3.org/2000/svg" width="1200" height="1700"><rect width="1200" height="1700" fill="white"/>"#.into(),
            lettering_runs: 0,
        };
        push_lettering(&mut page, 300.0, 200.0, 36.0, "雨夜来信");
        push_lettering(&mut page, 600.0, 200.0, 36.0, "明");
        push_lettering(&mut page, 600.0, 244.0, 36.0, "天");
        page.svg.push_str("</svg>");
        page
    }

    #[test]
    fn comic_export_rejects_missing_lettering_fonts() {
        let error = raster(&lettering_test_page(), &resvg::usvg::Options::default()).unwrap_err();
        assert!(error.to_string().contains("无法渲染部分气泡文字"));
    }

    #[test]
    fn comic_export_rasterizes_horizontal_and_vertical_chinese() {
        let options = raster_options();
        if !options.fontdb.faces().any(|face| {
            LETTERING_FAMILIES
                .split(", ")
                .any(|family| face.families.iter().any(|(name, _)| name == family))
        }) {
            eprintln!(
                "Skipping Chinese lettering raster test: no supported CJK test font installed"
            );
            return;
        }
        let page = raster(&lettering_test_page(), &options).unwrap();
        for (x, y) in [(300, 200), (600, 200), (600, 244)] {
            let dark_pixels = (y - 21..y + 21)
                .flat_map(|row| (x - 21..x + 21).map(move |col| (col, row)))
                .filter(|&(col, row)| page.pixel(col, row).is_some_and(|p| p.red() < 128))
                .count();
            assert!(dark_pixels > 30, "missing visible lettering at ({x}, {y})");
        }
    }

    #[test]
    fn image_url_and_validation_reject_invalid_input() {
        assert_eq!(
            image_url("https://example.com/v1/").unwrap(),
            "https://example.com/v1/images/generations"
        );
        assert!(image_url("file:///tmp/key").is_err());
        assert!(image_url("https://secret@example.com/v1").is_err());
        let mut doc = document();
        doc.pages[0].panels[0].rect.width = 1.2;
        assert!(validate(&doc).is_err());
        doc.pages[0].panels[0].rect.width = 0.9;
        doc.pages[0].panels[0].cast_ids.push("missing".into());
        assert!(validate(&doc).is_err());
    }

    #[test]
    fn project_reopens_and_art_requires_confirmation_and_current_inputs() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("project");
        let loaded = crate::project::create(&CreateProjectInput {
            name: "漫画".into(),
            root_path: root.to_string_lossy().into_owned(),
            mode: "idea".into(),
            writing_language: None,
        })
        .unwrap();
        let pid = loaded.summary.id.clone();
        let doc = save(&loaded.conn, &pid, &document()).unwrap();
        let panel_id = doc.pages[0].panels[0].id.clone();
        let (rid, _) = start_render(&loaded.conn, &pid, &doc.id, &panel_id, "test", None).unwrap();
        assert!(begin_render(&loaded.conn, &rid).unwrap());
        assert!(!begin_render(&loaded.conn, &rid).unwrap());
        let mut bytes = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(32, 32)
            .write_to(&mut bytes, image::ImageFormat::Png)
            .unwrap();
        finish_render(&loaded.conn, &root, &pid, &rid, bytes.get_ref()).unwrap();
        assert!(get(&loaded.conn, &pid, &doc.id).unwrap().pages[0].panels[0]
            .selected_render_id
            .is_none());
        let candidate = renders(&loaded.conn, &pid, &doc.id).unwrap()[0]
            .candidate_id
            .clone()
            .unwrap();
        drop(loaded);
        let mut loaded = crate::project::open(&root).unwrap();
        crate::candidates::accept(&mut loaded.conn, &pid, &candidate).unwrap();
        let selected = get(&loaded.conn, &pid, &doc.id).unwrap();
        assert_eq!(
            selected.pages[0].panels[0].selected_render_id.as_deref(),
            Some(rid.as_str())
        );
        assert!(save(&loaded.conn, &pid, &doc).is_err());
        assert!(checks(&loaded.conn, &pid, &selected).unwrap().is_empty());
        assert!(
            page_svg(&loaded.conn, &root, &pid, &selected, &selected.pages[0].id)
                .unwrap()
                .contains("data:image/png;base64")
        );
        let exported = export(&loaded.conn, &root, &pid, &doc.id, "png").unwrap();
        assert!(Path::new(&exported[0]).exists());
        let pdf = export(&loaded.conn, &root, &pid, &doc.id, "pdf").unwrap();
        assert!(std::fs::read(&pdf[0]).unwrap().starts_with(b"%PDF"));
        let mut changed = selected;
        changed.pages[0].panels[0].description = "白天的车站".into();
        save(&loaded.conn, &pid, &changed).unwrap();
        assert!(select_art(&loaded.conn, &pid, &rid).is_err());
        assert!(export(&loaded.conn, &root, &pid, &doc.id, "png").is_err());
        assert!(asset_path(&root, "assets/comic/../../project.json").is_err());
    }

    #[test]
    fn reference_trials_and_cross_episode_profiles_target_only_affected_panels() {
        use crate::comic_visual::{self as visual, VisualUpdate};

        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("project");
        let loaded = crate::project::create(&CreateProjectInput {
            name: "连载".into(),
            root_path: root.to_string_lossy().into_owned(),
            mode: "idea".into(),
            writing_language: None,
        })
        .unwrap();
        let conn = &loaded.conn;
        let pid = &loaded.summary.id;
        let mut first = document();
        first.cast = vec![
            ComicCast {
                id: "lin".into(),
                name: "林澈".into(),
                appearance: "短发".into(),
                outfit: "制服".into(),
                source_character_id: Some("project-lin".into()),
            },
            ComicCast {
                id: "an".into(),
                name: "安夏".into(),
                appearance: "长发".into(),
                outfit: "围巾".into(),
                source_character_id: Some("project-an".into()),
            },
        ];
        first.pages[0].panels[0].cast_ids = vec!["lin".into()];
        first.pages[0].panels[0].rect.height = 0.4;
        let mut group = first.pages[0].panels[0].clone();
        group.id = id();
        group.rect.y = 0.5;
        group.shot = "close-up".into();
        group.cast_ids.push("an".into());
        first.pages[0].panels.push(group);
        let first = save(conn, pid, &first).unwrap();
        let mut second = document();
        second.cast = first.cast.clone();
        second.cast[0].id = "lin-2".into();
        second.cast[0].outfit = "便服".into();
        second.pages[0].panels[0].cast_ids = vec!["lin-2".into()];
        let second = save(conn, pid, &second).unwrap();

        let mut bytes = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(32, 32)
            .write_to(&mut bytes, image::ImageFormat::Png)
            .unwrap();
        let reference = temp.path().join("reference.png");
        std::fs::write(&reference, bytes.get_ref()).unwrap();
        for change in [
            VisualUpdate::Profile {
                cast_id: "lin".into(),
                appearance: "短发、左眉浅疤".into(),
            },
            VisualUpdate::ImportReference {
                cast_id: "lin".into(),
                path: reference.to_string_lossy().into(),
            },
            VisualUpdate::Mode { enabled: true },
        ] {
            visual::update(conn, &root, pid, &first, "model", change).unwrap();
        }
        let solo = &first.pages[0].panels[0];
        let group = &first.pages[0].panels[1];
        let other = &second.pages[0].panels[0];
        let other_inputs = visual::inputs(conn, pid, &second, other).unwrap();
        assert_eq!(other_inputs[0].appearance, "短发、左眉浅疤");
        assert_eq!(other_inputs[0].outfit, "便服");
        assert!(other_inputs[0].reference_hash.is_some());

        let draw_and_review = |panel: &ComicPanel| {
            let (rid, drawing) =
                start_render(conn, pid, &first.id, &panel.id, "model", Some(&root)).unwrap();
            assert_eq!(drawing.references.len(), 1);
            assert!(drawing.prompt.contains("Reference image 1 depicts 林澈"));
            assert!(!drawing.prompt.contains("depicts 安夏"));
            begin_render(conn, &rid).unwrap();
            finish_render(conn, &root, pid, &rid, bytes.get_ref()).unwrap();
            select_art(conn, pid, &rid).unwrap();
            let saved = get(conn, pid, &first.id).unwrap();
            visual::update(
                conn,
                &root,
                pid,
                &saved,
                "model",
                VisualUpdate::ApproveTrial {
                    panel_id: panel.id.clone(),
                },
            )
            .unwrap();
        };

        let solo_inputs = visual::inputs(conn, pid, &first, solo).unwrap();
        let missing = || visual::missing_trials(conn, &first, solo, &solo_inputs, "model").unwrap();
        assert_eq!(missing().len(), 2);
        draw_and_review(solo);
        assert_eq!(missing()[0].panel_id, group.id);
        draw_and_review(group);
        assert!(missing().is_empty());
        assert!(
            !visual::missing_trials(conn, &second, other, &other_inputs, "model")
                .unwrap()
                .is_empty()
        );

        let mut pairing = first.clone();
        pairing.cast.push(ComicCast {
            id: "new-partner".into(),
            name: "新搭档".into(),
            appearance: "短发".into(),
            outfit: String::new(),
            source_character_id: None,
        });
        let new_group = &mut pairing.pages[0].panels[1];
        new_group.cast_ids[1] = "new-partner".into();
        let new_group = &pairing.pages[0].panels[1];
        let group_inputs = visual::inputs(conn, pid, &pairing, new_group).unwrap();
        let missing_group =
            visual::missing_trials(conn, &pairing, new_group, &group_inputs, "model").unwrap();
        assert_eq!(missing_group.len(), 1);
        assert_eq!(missing_group[0].label, "林澈、新搭档同框试画");
        assert_eq!(missing_group[0].panel_id, new_group.id);

        let first = get(conn, pid, &first.id).unwrap();
        assert!(checks(conn, pid, &first).unwrap().is_empty());
        let solo = &first.pages[0].panels[0];
        let selected = solo.selected_render_id.clone();
        visual::update(
            conn,
            &root,
            pid,
            &first,
            "model",
            VisualUpdate::PanelLook {
                panel_id: solo.id.clone(),
                cast_id: "lin".into(),
                appearance: "红色雨衣".into(),
            },
        )
        .unwrap();
        let affected = checks(conn, pid, &first).unwrap();
        assert_eq!(affected.len(), 1);
        assert_eq!(affected[0].panel_id, solo.id);
        assert_eq!(
            get(conn, pid, &first.id).unwrap().pages[0].panels[0].selected_render_id,
            selected
        );

        let items = queue_items(conn, pid, &first, "model").unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].panel_id, solo.id);
        assert_eq!(items[0].status, "ready");
        assert!(items[0].reason.contains("林澈的本格造型已变更"));
        let other_items = queue_items(conn, pid, &second, "model").unwrap();
        assert_eq!(other_items[0].status, "trial");
        assert_eq!(other_items[0].trials[0].panel_id, other.id);

        let first_id = first.id.clone();
        let second_id = second.id.clone();
        let pid = pid.clone();
        drop(loaded);
        let reopened = crate::project::open(&root).unwrap();
        let first = get(&reopened.conn, &pid, &first_id).unwrap();
        let second = get(&reopened.conn, &pid, &second_id).unwrap();
        assert_eq!(checks(&reopened.conn, &pid, &first).unwrap().len(), 1);
        assert_eq!(
            visual::inputs(&reopened.conn, &pid, &second, &second.pages[0].panels[0]).unwrap()[0]
                .appearance,
            "短发、左眉浅疤"
        );
    }

    #[test]
    fn storyboard_candidate_cannot_overwrite_newer_edits_or_cross_branch() {
        let temp = tempfile::tempdir().unwrap();
        let mut loaded = crate::project::create(&CreateProjectInput {
            name: "测试".into(),
            root_path: temp.path().join("project").to_string_lossy().into_owned(),
            mode: "idea".into(),
            writing_language: None,
        })
        .unwrap();
        let pid = loaded.summary.id.clone();
        let doc = save(&loaded.conn, &pid, &document()).unwrap();
        let candidate = propose_storyboard(&loaded.conn, &pid, &doc).unwrap();
        save(&loaded.conn, &pid, &doc).unwrap();
        assert!(crate::candidates::accept(&mut loaded.conn, &pid, &candidate.id).is_err());
        crate::branches::create(&loaded.conn, &pid, "支线", None).unwrap();
        assert!(get(&loaded.conn, &pid, &doc.id).is_err());
        assert!(list(&loaded.conn, &pid).unwrap().is_empty());
    }

    #[test]
    fn interrupted_jobs_are_recoverable_and_lettering_is_checked() {
        let temp = tempfile::tempdir().unwrap();
        let loaded = crate::project::create(&CreateProjectInput {
            name: "检查".into(),
            root_path: temp.path().join("project").to_string_lossy().into_owned(),
            mode: "idea".into(),
            writing_language: None,
        })
        .unwrap();
        let pid = &loaded.summary.id;
        let mut doc = save(&loaded.conn, pid, &document()).unwrap();
        let panel_id = doc.pages[0].panels[0].id.clone();
        let (rid, _) = start_render(&loaded.conn, pid, &doc.id, &panel_id, "test", None).unwrap();
        recover_jobs(&loaded.conn, pid, &[format!("comic:{rid}")]).unwrap();
        assert_eq!(
            renders(&loaded.conn, pid, &doc.id).unwrap()[0].status,
            "queued"
        );
        recover_jobs(&loaded.conn, pid, &[]).unwrap();
        assert_eq!(
            renders(&loaded.conn, pid, &doc.id).unwrap()[0].status,
            "interrupted"
        );
        assert!(start_render(&loaded.conn, pid, &doc.id, &panel_id, "test", None).is_ok());
        assert!(crate::agent::next_actions(&loaded.conn, pid)
            .unwrap()
            .iter()
            .any(|a| a.key == "comic_art"));
        doc.pages[0].panels[0].bubbles.push(ComicBubble {
            id: id(),
            kind: "speech".into(),
            speaker: String::new(),
            text: "很长的中文对白".repeat(20),
            rect: ComicRect {
                x: 0.1,
                y: 0.1,
                width: 0.2,
                height: 0.08,
            },
            font_size: 26.0,
            vertical: false,
            tail_x: 0.3,
            tail_y: 0.3,
        });
        assert!(checks(&loaded.conn, pid, &doc)
            .unwrap()
            .iter()
            .any(|c| c.message.contains("文字溢出")));
        doc.pages[0].panels[0].bubbles[0].text = "<script>&".into();
        let svg = page_svg(&loaded.conn, &loaded.root, pid, &doc, &doc.pages[0].id).unwrap();
        assert!(!svg.contains("<script>"));
        assert!(svg.contains("&lt;"));
    }

    #[tokio::test]
    async fn image_connection_check_is_read_only_and_does_not_expose_provider_errors() {
        use std::io::{BufRead, Write};
        for (status, body, ok) in [
            (200, r#"{"data":[{"id":"image-test"}]}"#, true),
            (401, "provider echoed secret-fixture", false),
            (404, "unsupported", false),
        ] {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let address = listener.local_addr().unwrap();
            let worker = std::thread::spawn(move || {
                let (mut stream, _) = listener.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(10)))
                    .unwrap();
                let mut reader = std::io::BufReader::new(stream.try_clone().unwrap());
                let mut headers = String::new();
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    if line == "\r\n" {
                        break;
                    }
                    headers.push_str(&line);
                }
                assert!(headers.starts_with("GET /v1/models HTTP/1.1"));
                assert!(headers
                    .to_lowercase()
                    .contains("authorization: bearer image-fixture-key"));
                write!(stream,"HTTP/1.1 {status} OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
            });
            let config = ComicImageConfig {
                base_url: format!("http://{address}/v1/images/generations"),
                model: "image-test".into(),
                has_api_key: true,
                ..Default::default()
            };
            let result = test_image_service(&config, "image-fixture-key").await;
            assert_eq!(result.ok, ok);
            assert!(!result.message.contains("secret-fixture"));
            worker.join().unwrap();
        }
    }

    #[tokio::test]
    async fn reference_images_are_sent_to_edit_endpoint_in_prompt_order() {
        use std::io::{BufRead, Read, Write};

        let root = tempfile::tempdir().unwrap();
        let mut png = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(32, 32)
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        let (first_path, first_hash, _, _) = store_image(root.path(), png.get_ref(), None).unwrap();
        let first_url =
            crate::comic_visual::read_reference(root.path(), &first_path, &first_hash).unwrap();
        let mut second_png = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(16, 16)
            .write_to(&mut second_png, image::ImageFormat::Png)
            .unwrap();
        let (second_path, second_hash, _, _) =
            store_image(root.path(), second_png.get_ref(), None).unwrap();
        let second_url =
            crate::comic_visual::read_reference(root.path(), &second_path, &second_hash).unwrap();

        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let worker = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(10)))
                .unwrap();
            let mut reader = std::io::BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            assert!(line.starts_with("POST /v1/images/edits "));
            let mut length = 0;
            loop {
                line.clear();
                assert!(reader.read_line(&mut line).unwrap() > 0);
                if line == "\r\n" {
                    break;
                }
                if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    length = value.trim().parse::<usize>().unwrap();
                }
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            let value: serde_json::Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(
                value["images"],
                json!([{"image_url": first_url}, {"image_url": second_url}])
            );
            assert_eq!(
                value["prompt"],
                "Reference image 1 is Lin. Reference image 2 is An."
            );
            let response = r#"{"data":[{"b64_json":"aW1hZ2U="}]}"#;
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{response}",
                response.len()
            )
            .unwrap();
        });
        let config = ComicImageConfig {
            base_url: format!("http://{address}/v1/images/generations"),
            ..Default::default()
        };
        let bytes = generate_image(
            &config,
            "fixture-key",
            &PanelDrawing {
                prompt: "Reference image 1 is Lin. Reference image 2 is An.".into(),
                ratio: 1.0,
                reference_root: Some(root.path().to_path_buf()),
                references: vec![(first_path, first_hash), (second_path, second_hash)],
            },
            Arc::new(AtomicBool::new(false)),
        )
        .await
        .unwrap();
        assert_eq!(bytes, b"image");
        worker.join().unwrap();
    }

    #[tokio::test]
    async fn compatible_image_api_uses_panel_size_and_falls_back_on_size_rejection() {
        use std::io::{BufRead, Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let worker = std::thread::spawn(move || {
            for (status, size) in [(429, "1536x704"), (400, "1536x704"), (200, "1792x1024")] {
                let (mut stream, _) = listener.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(10)))
                    .unwrap();
                let mut reader = std::io::BufReader::new(stream.try_clone().unwrap());
                let mut length = 0;
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    if line == "\r\n" {
                        break;
                    }
                    if line.to_lowercase().starts_with("content-length:") {
                        length = line
                            .split(':')
                            .nth(1)
                            .unwrap()
                            .trim()
                            .parse::<usize>()
                            .unwrap();
                    }
                }
                let mut body = vec![0; length];
                reader.read_exact(&mut body).unwrap();
                let value: serde_json::Value = serde_json::from_slice(&body).unwrap();
                assert_eq!(value["model"], "image-test");
                assert_eq!(value["n"], 1);
                assert_eq!(value["size"], size);
                let response = match status {
                    200 => r#"{"data":[{"b64_json":"aW1hZ2U="}]}"#,
                    400 => r#"{"error":{"param":"size","message":"provider-private-detail"}}"#,
                    _ => "{}",
                };
                write!(stream,"HTTP/1.1 {status} OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{response}",response.len()).unwrap();
            }
        });
        let config = ComicImageConfig {
            base_url: format!("http://{address}/v1"),
            model: "image-test".into(),
            has_api_key: true,
            ..Default::default()
        };
        let mut doc = document();
        doc.pages[0].panels[0].rect.height = 0.30;
        let panel = &doc.pages[0].panels[0];
        let bytes = generate_image(
            &config,
            "test-placeholder-key",
            &PanelDrawing {
                prompt: panel_prompt(&doc, panel),
                reference_root: None,
                references: vec![],
                ratio: panel_aspect_ratio(panel),
            },
            Arc::new(AtomicBool::new(false)),
        )
        .await
        .unwrap();
        assert_eq!(bytes, b"image");
        worker.join().unwrap();
    }
}

use std::path::Path;

use base64::{engine::general_purpose::STANDARD, Engine};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::comic;
use crate::domain::{ComicCast, ComicEpisode, ComicPanel};
use crate::error::{AppError, AppResult};

fn fail(message: impl Into<String>) -> AppError {
    AppError::Message(message.into())
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    cast_id: String,
    appearance: String,
    reference_hash: Option<String>,
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PanelLook {
    panel_id: String,
    cast_id: String,
    appearance: String,
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct VisualState {
    reference_mode: bool,
    profiles: Vec<Profile>,
    panel_looks: Vec<PanelLook>,
    approved_trials: Vec<String>,
}

#[derive(Deserialize, specta::Type)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum VisualUpdate {
    Mode {
        enabled: bool,
    },
    Profile {
        cast_id: String,
        appearance: String,
    },
    ImportReference {
        cast_id: String,
        path: String,
    },
    UseSelectedReference {
        cast_id: String,
        panel_id: String,
    },
    ClearReference {
        cast_id: String,
    },
    PanelLook {
        panel_id: String,
        cast_id: String,
        appearance: String,
    },
    ApproveTrial {
        panel_id: String,
    },
}

#[derive(Serialize)]
pub(super) struct VisualInput {
    pub cast_id: String,
    pub name: String,
    pub appearance: String,
    pub outfit: String,
    pub panel_look: String,
    pub reference_hash: Option<String>,
    #[serde(skip)]
    pub reference_path: Option<String>,
}

pub enum ReferenceChange {
    Keep,
    Set(String, String),
    Clear,
}

fn active_branch(conn: &Connection, pid: &str) -> AppResult<String> {
    crate::branches::current(conn, pid)?.ok_or_else(|| fail("项目没有活动分支"))
}

fn profile_key(doc: &ComicEpisode, cast: &ComicCast) -> String {
    match &cast.source_character_id {
        Some(id) => format!("character:{id}"),
        None => format!("episode:{}:{}", doc.id, cast.id),
    }
}

fn profile(
    conn: &Connection,
    pid: &str,
    branch: &str,
    doc: &ComicEpisode,
    cast: &ComicCast,
) -> AppResult<Option<(String, Option<String>, Option<String>)>> {
    Ok(conn
        .query_row(
            "SELECT appearance,reference_path,reference_hash FROM comic_visual_profile
         WHERE project_id=?1 AND branch_id=?2 AND profile_key=?3",
            params![pid, branch, profile_key(doc, cast)],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?)
}

fn reference_mode(conn: &Connection, pid: &str, branch: &str) -> AppResult<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM comic_reference_mode WHERE project_id=?1 AND branch_id=?2)",
        params![pid, branch],
        |row| row.get(0),
    )?)
}

pub fn storyboard_document(
    conn: &Connection,
    pid: &str,
    doc: &ComicEpisode,
) -> AppResult<ComicEpisode> {
    let branch = active_branch(conn, pid)?;
    let mut effective = doc.clone();
    for (cast, base) in effective.cast.iter_mut().zip(&doc.cast) {
        if let Some((appearance, _, _)) = profile(conn, pid, &branch, doc, base)? {
            cast.appearance = appearance;
        }
    }
    Ok(effective)
}

pub fn inputs(
    conn: &Connection,
    pid: &str,
    doc: &ComicEpisode,
    panel: &ComicPanel,
) -> AppResult<Vec<VisualInput>> {
    let branch = active_branch(conn, pid)?;
    let enabled = reference_mode(conn, pid, &branch)?;
    let mut inputs = Vec::new();
    for cast in doc
        .cast
        .iter()
        .filter(|cast| panel.cast_ids.contains(&cast.id))
    {
        let (appearance, path, hash) = profile(conn, pid, &branch, doc, cast)?
            .unwrap_or_else(|| (cast.appearance.clone(), None, None));
        let panel_look = conn.query_row(
            "SELECT appearance FROM comic_panel_look WHERE episode_id=?1 AND panel_id=?2 AND cast_id=?3",
            params![doc.id, panel.id, cast.id],
            |row| row.get(0),
        ).optional()?.unwrap_or_default();
        inputs.push(VisualInput {
            cast_id: cast.id.clone(),
            name: cast.name.clone(),
            appearance,
            outfit: cast.outfit.clone(),
            panel_look,
            reference_hash: hash.filter(|_| enabled),
            reference_path: path.filter(|_| enabled),
        });
    }
    Ok(inputs)
}

pub fn input_hash(
    doc: &ComicEpisode,
    panel: &ComicPanel,
    inputs: &[VisualInput],
) -> AppResult<String> {
    if inputs.iter().all(|input| {
        input.panel_look.is_empty()
            && input.reference_hash.is_none()
            && doc
                .cast
                .iter()
                .any(|cast| cast.id == input.cast_id && cast.appearance == input.appearance)
    }) {
        return Ok(comic::panel_hash(doc, panel));
    }
    Ok(crate::hash_text(&serde_json::to_string(&(
        &doc.style,
        &panel.shot,
        &panel.description,
        inputs,
    ))?))
}

fn trial_fingerprint(
    doc: &ComicEpisode,
    input: &VisualInput,
    model: &str,
    category: &str,
) -> AppResult<String> {
    Ok(crate::hash_text(&serde_json::to_string(&(
        &doc.style,
        &input.cast_id,
        &input.name,
        &input.appearance,
        &input.outfit,
        &input.reference_hash,
        model,
        category,
    ))?))
}

fn trial_approved(conn: &Connection, eid: &str, key: &str) -> AppResult<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM comic_visual_trial WHERE episode_id=?1 AND fingerprint=?2)",
        params![eid, key],
        |row| row.get(0),
    )?)
}

#[derive(Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ComicTrialTask {
    pub page_id: String,
    pub panel_id: String,
    pub label: String,
}

fn trial_categories(panel: &ComicPanel) -> Vec<(String, &'static str)> {
    let mut categories = Vec::new();
    if panel.shot == "close-up" {
        categories.push(("特写".into(), "特写"));
    }
    if panel.shot == "wide" {
        categories.push(("远景".into(), "远景"));
    }
    let mut group = panel.cast_ids.clone();
    group.sort();
    group.dedup();
    if group.len() > 1 {
        categories.push((format!("group:{}", serde_json::json!(group)), "同框"));
    }
    categories
}

pub(super) fn missing_trials(
    conn: &Connection,
    doc: &ComicEpisode,
    target: &ComicPanel,
    inputs: &[VisualInput],
    model: &str,
) -> AppResult<Vec<ComicTrialTask>> {
    let target_categories = trial_categories(target);
    let mut missing = Vec::new();
    for input in inputs.iter().filter(|input| input.reference_hash.is_some()) {
        let mut seen = std::collections::HashSet::new();
        for page in &doc.pages {
            for panel in page
                .panels
                .iter()
                .filter(|p| p.cast_ids.contains(&input.cast_id))
            {
                for (category, label) in trial_categories(panel) {
                    if label == "同框" && !target_categories.iter().any(|(key, _)| key == &category)
                    {
                        continue;
                    }
                    if seen.insert(category.clone())
                        && !trial_approved(
                            conn,
                            &doc.id,
                            &trial_fingerprint(doc, input, model, &category)?,
                        )?
                    {
                        let label = if label == "同框" {
                            let names = doc
                                .cast
                                .iter()
                                .filter(|cast| panel.cast_ids.contains(&cast.id))
                                .map(|cast| cast.name.as_str())
                                .collect::<Vec<_>>()
                                .join("、");
                            format!("{names}同框试画")
                        } else {
                            format!("{}的{label}试画", input.name)
                        };
                        if !missing.iter().any(|task: &ComicTrialTask| {
                            task.panel_id == panel.id && task.label == label
                        }) {
                            missing.push(ComicTrialTask {
                                page_id: page.id.clone(),
                                panel_id: panel.id.clone(),
                                label,
                            });
                        }
                    }
                }
            }
        }
        if seen.is_empty()
            && !trial_approved(
                conn,
                &doc.id,
                &trial_fingerprint(doc, input, model, "单格")?,
            )?
        {
            if let Some(page) = doc
                .pages
                .iter()
                .find(|page| page.panels.iter().any(|p| p.id == target.id))
            {
                missing.push(ComicTrialTask {
                    page_id: page.id.clone(),
                    panel_id: target.id.clone(),
                    label: format!("{}的单格试画", input.name),
                });
            }
        }
    }
    Ok(missing)
}

pub fn state(
    conn: &Connection,
    pid: &str,
    doc: &ComicEpisode,
    model: &str,
) -> AppResult<VisualState> {
    let branch = active_branch(conn, pid)?;
    let reference_mode = reference_mode(conn, pid, &branch)?;
    let mut profiles = Vec::new();
    for cast in &doc.cast {
        if let Some((appearance, _, reference_hash)) = profile(conn, pid, &branch, doc, cast)? {
            profiles.push(Profile {
                cast_id: cast.id.clone(),
                appearance,
                reference_hash,
            });
        }
    }
    let mut stmt = conn.prepare(
        "SELECT panel_id,cast_id,appearance FROM comic_panel_look WHERE episode_id=?1 ORDER BY panel_id,cast_id",
    )?;
    let panel_looks = stmt
        .query_map([&doc.id], |row| {
            Ok(PanelLook {
                panel_id: row.get(0)?,
                cast_id: row.get(1)?,
                appearance: row.get(2)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let mut appeared = std::collections::HashSet::new();
    let mut unapproved = std::collections::HashSet::new();
    let mut reviewed = std::collections::HashSet::new();
    if reference_mode {
        for panel in doc.pages.iter().flat_map(|page| &page.panels) {
            let mut group = panel.cast_ids.clone();
            group.sort();
            group.dedup();
            for input in inputs(conn, pid, doc, panel)? {
                if input.reference_hash.is_none()
                    || !reviewed.insert((input.cast_id.clone(), group.clone()))
                {
                    continue;
                }
                if !missing_trials(conn, doc, panel, std::slice::from_ref(&input), model)?
                    .is_empty()
                {
                    unapproved.insert(input.cast_id.clone());
                }
                appeared.insert(input.cast_id);
            }
        }
    }
    let approved_trials = doc
        .cast
        .iter()
        .filter(|cast| appeared.contains(&cast.id) && !unapproved.contains(&cast.id))
        .map(|cast| cast.id.clone())
        .collect();
    Ok(VisualState {
        reference_mode,
        profiles,
        panel_looks,
        approved_trials,
    })
}

fn cast<'a>(doc: &'a ComicEpisode, cast_id: &str) -> AppResult<&'a ComicCast> {
    doc.cast
        .iter()
        .find(|cast| cast.id == cast_id)
        .ok_or_else(|| fail("找不到角色档案"))
}

fn save_profile(
    conn: &Connection,
    pid: &str,
    doc: &ComicEpisode,
    cast_id: &str,
    appearance: Option<String>,
    reference: ReferenceChange,
) -> AppResult<()> {
    let branch = active_branch(conn, pid)?;
    let cast = cast(doc, cast_id)?;
    let (old_appearance, path, hash) = profile(conn, pid, &branch, doc, cast)?
        .unwrap_or_else(|| (cast.appearance.clone(), None, None));
    let appearance = appearance.unwrap_or(old_appearance);
    if appearance.chars().count() > 4000 {
        return Err(fail("固定外貌最多 4000 字"));
    }
    let (path, hash) = match reference {
        ReferenceChange::Keep => (path, hash),
        ReferenceChange::Set(path, hash) => (Some(path), Some(hash)),
        ReferenceChange::Clear => (None, None),
    };
    conn.execute(
        "INSERT INTO comic_visual_profile(project_id,branch_id,profile_key,appearance,reference_path,reference_hash)
         VALUES(?1,?2,?3,?4,?5,?6)
         ON CONFLICT(project_id,branch_id,profile_key) DO UPDATE SET
           appearance=excluded.appearance, reference_path=excluded.reference_path, reference_hash=excluded.reference_hash",
        params![pid, branch, profile_key(doc, cast), appearance, path, hash],
    )?;
    Ok(())
}

fn selected_art(
    conn: &Connection,
    pid: &str,
    doc: &ComicEpisode,
    panel: &ComicPanel,
) -> AppResult<(String, String, String, String, String)> {
    let rid = panel
        .selected_render_id
        .as_deref()
        .ok_or_else(|| fail("请先确认选用这一格的画面"))?;
    conn.query_row(
        "SELECT id,asset_path,asset_hash,input_hash,model FROM comic_render
         WHERE id=?1 AND project_id=?2 AND episode_id=?3 AND panel_id=?4 AND status='ready'",
        params![rid, pid, doc.id, panel.id],
        |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
            ))
        },
    )
    .optional()?
    .ok_or_else(|| fail("找不到已选画面"))
}

pub fn update(
    conn: &Connection,
    root: &Path,
    pid: &str,
    doc: &ComicEpisode,
    model: &str,
    update: VisualUpdate,
) -> AppResult<()> {
    match update {
        VisualUpdate::Mode { enabled } => {
            let branch = active_branch(conn, pid)?;
            if enabled {
                conn.execute(
                    "INSERT OR IGNORE INTO comic_reference_mode VALUES(?1,?2)",
                    params![pid, branch],
                )?;
            } else {
                conn.execute(
                    "DELETE FROM comic_reference_mode WHERE project_id=?1 AND branch_id=?2",
                    params![pid, branch],
                )?;
            }
        }
        VisualUpdate::Profile {
            cast_id,
            appearance,
        } => save_profile(
            conn,
            pid,
            doc,
            &cast_id,
            Some(appearance.trim().into()),
            ReferenceChange::Keep,
        )?,
        VisualUpdate::ImportReference { cast_id, path } => {
            cast(doc, &cast_id)?;
            let path = Path::new(&path);
            if std::fs::metadata(path)?.len() > 32 * 1024 * 1024 {
                return Err(fail("图片超过 32 MB"));
            }
            let (relative, hash, _, _) =
                comic::store_image(root, &std::fs::read(path)?, Some(1024))?;
            if let Err(error) = save_profile(
                conn,
                pid,
                doc,
                &cast_id,
                None,
                ReferenceChange::Set(relative.clone(), hash),
            ) {
                let _ = std::fs::remove_file(root.join(relative));
                return Err(error);
            }
        }
        VisualUpdate::UseSelectedReference { cast_id, panel_id } => {
            cast(doc, &cast_id)?;
            let panel = comic::panel(doc, &panel_id)?;
            if panel.cast_ids.len() != 1 || panel.cast_ids.first() != Some(&cast_id) {
                return Err(fail("请选用仅有该角色出场的单格作为参考"));
            }
            let (_, path, _, _, _) = selected_art(conn, pid, doc, panel)?;
            let (relative, hash, _, _) = comic::store_image(
                root,
                &std::fs::read(comic::asset_path(root, &path)?)?,
                Some(1024),
            )?;
            if let Err(error) = save_profile(
                conn,
                pid,
                doc,
                &cast_id,
                None,
                ReferenceChange::Set(relative.clone(), hash),
            ) {
                let _ = std::fs::remove_file(root.join(relative));
                return Err(error);
            }
        }
        VisualUpdate::ClearReference { cast_id } => {
            save_profile(conn, pid, doc, &cast_id, None, ReferenceChange::Clear)?
        }
        VisualUpdate::PanelLook {
            panel_id,
            cast_id,
            appearance,
        } => {
            if !comic::panel(doc, &panel_id)?.cast_ids.contains(&cast_id) {
                return Err(fail("该角色没有在这一格出场"));
            }
            let appearance = appearance.trim();
            if appearance.chars().count() > 2000 {
                return Err(fail("分格造型最多 2000 字"));
            }
            if appearance.is_empty() {
                conn.execute("DELETE FROM comic_panel_look WHERE episode_id=?1 AND panel_id=?2 AND cast_id=?3", params![doc.id, panel_id, cast_id])?;
            } else {
                conn.execute(
                    "INSERT INTO comic_panel_look VALUES(?1,?2,?3,?4)
                     ON CONFLICT(episode_id,panel_id,cast_id) DO UPDATE SET appearance=excluded.appearance",
                    params![doc.id, panel_id, cast_id, appearance],
                )?;
            }
        }
        VisualUpdate::ApproveTrial { panel_id } => {
            let panel = comic::panel(doc, &panel_id)?;
            let inputs = inputs(conn, pid, doc, panel)?;
            let (rid, _, _, hash, render_model) = selected_art(conn, pid, doc, panel)?;
            if render_model != model || hash != input_hash(doc, panel, &inputs)? {
                return Err(fail("请先选用按当前模型与角色档案试画的画面"));
            }
            let mut categories = trial_categories(panel);
            if categories.is_empty() {
                categories.push(("单格".into(), "单格"));
            }
            let tx = conn.unchecked_transaction()?;
            for input in inputs.iter().filter(|input| input.reference_hash.is_some()) {
                for (category, _) in &categories {
                    tx.execute(
                        "INSERT OR REPLACE INTO comic_visual_trial VALUES(?1,?2,?3)",
                        params![doc.id, trial_fingerprint(doc, input, model, category)?, rid],
                    )?;
                }
            }
            tx.commit()?;
        }
    }
    Ok(())
}

pub fn reference_data(
    conn: &Connection,
    root: &Path,
    pid: &str,
    doc: &ComicEpisode,
    cast_id: &str,
) -> AppResult<String> {
    let branch = active_branch(conn, pid)?;
    let (_, path, hash) = profile(conn, pid, &branch, doc, cast(doc, cast_id)?)?
        .ok_or_else(|| fail("角色没有参考图"))?;
    read_reference(
        root,
        path.as_deref().unwrap_or_default(),
        hash.as_deref().unwrap_or_default(),
    )
}

pub fn read_reference(root: &Path, path: &str, expected_hash: &str) -> AppResult<String> {
    let path = comic::asset_path(root, path)?;
    if std::fs::metadata(&path)?.len() > 8 * 1024 * 1024 {
        return Err(fail("参考图超过 8 MB"));
    }
    let encoded = STANDARD.encode(std::fs::read(path)?);
    if crate::hash_text(&encoded) != expected_hash {
        return Err(fail("参考图内容已变化，请重新确认参考图"));
    }
    Ok(format!("data:image/png;base64,{encoded}"))
}

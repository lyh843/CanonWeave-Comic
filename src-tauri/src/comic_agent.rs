//! Author-delegated edits of the comic document. No generic candidate/SQL tools.

use std::path::{Component, Path, PathBuf};

use rusqlite::{params, Connection};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::{
    comic,
    domain::ComicEpisode,
    error::{AppError, AppResult},
};

pub(crate) struct Scope {
    pub project_id: String,
    pub root: PathBuf,
    branch: Option<String>,
}

impl Scope {
    pub fn capture(project: &crate::project::LoadedProject) -> AppResult<Self> {
        let project_id = project.summary.id.clone();
        let branch = crate::branches::current(&project.conn, &project_id)?;
        Ok(Self {
            project_id,
            root: project.root.clone(),
            branch,
        })
    }

    pub fn verify(&self, project: &crate::project::LoadedProject) -> AppResult<()> {
        if project.summary.id != self.project_id || project.root != self.root {
            return Err(fail("项目已切换，请在目标项目重新发送任务"));
        }
        self.verify_branch(&project.conn)
    }

    pub fn verify_branch(&self, conn: &Connection) -> AppResult<()> {
        if crate::branches::current(conn, &self.project_id)? != self.branch {
            return Err(fail("活动分支已切换，请在目标分支重新发送任务"));
        }
        Ok(())
    }
}

pub(crate) fn image_path(root: &Path, path: &str) -> AppResult<PathBuf> {
    let path = Path::new(path);
    if path.as_os_str().is_empty()
        || path
            .components()
            .any(|p| !matches!(p, Component::Normal(_)))
    {
        return Err(fail("请使用项目内的相对图片路径"));
    }
    let root = root.canonicalize()?;
    let path = root.join(path).canonicalize()?;
    if !path.starts_with(&root) || !path.is_file() {
        return Err(fail("素材必须是项目内的图片文件"));
    }
    Ok(path)
}

fn fail(message: impl Into<String>) -> AppError {
    AppError::Message(message.into())
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Target {
    Episode,
    Page,
    Panel,
    Bubble,
    Cast,
}

impl Target {
    fn collection(self) -> &'static str {
        match self {
            Self::Episode => "",
            Self::Page => "pages",
            Self::Panel => "panels",
            Self::Bubble => "bubbles",
            Self::Cast => "cast",
        }
    }

    fn fields(self) -> &'static [&'static str] {
        match self {
            Self::Episode => &[
                "title",
                "script",
                "style",
                "readingDirection",
                "outlineId",
                "references",
            ],
            Self::Page => &["title", "hook", "layoutReviewed"],
            Self::Panel => &[
                "purpose",
                "shot",
                "description",
                "castIds",
                "rect",
                "shape",
                "corners",
                "cropX",
                "cropY",
                "zoom",
            ],
            Self::Bubble => &[
                "kind", "speaker", "text", "rect", "style", "fontSize", "vertical", "tailX",
                "tailY",
            ],
            Self::Cast => &["name", "appearance", "outfit", "sourceCharacterId"],
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum Action {
    Add,
    Edit,
    Remove,
    Reorder,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Edit {
    action: Action,
    target: Target,
    id: Option<String>,
    page_id: Option<String>,
    panel_id: Option<String>,
    value: Option<Value>,
    ids: Option<Vec<String>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Input {
    episode_id: Option<String>,
    base_revision: Option<i32>,
    title: Option<String>,
    operations: Vec<Edit>,
}

fn index(list: &[Value], id: Option<&str>) -> AppResult<usize> {
    let id = id
        .filter(|id| !id.is_empty())
        .ok_or_else(|| fail("缺少目标 ID，请先读取漫画"))?;
    list.iter()
        .position(|value| value["id"].as_str() == Some(id))
        .ok_or_else(|| fail(format!("找不到目标 {id}，请重新读取漫画")))
}

fn list<'a>(value: &'a mut Value, key: &str) -> AppResult<&'a mut Vec<Value>> {
    value[key]
        .as_array_mut()
        .ok_or_else(|| fail(format!("{key} 必须是数组")))
}

fn patch(target: Target, current: &mut Value, values: Option<Value>) -> AppResult<()> {
    let patch = values
        .as_ref()
        .and_then(Value::as_object)
        .ok_or_else(|| fail("edit 需要 value 对象"))?;
    for (key, value) in patch {
        if !target.fields().contains(&key.as_str()) {
            return Err(fail(format!("不能修改字段 {key}；内容增删使用独立操作")));
        }
        if key == "rect" {
            let coordinates = value
                .as_object()
                .ok_or_else(|| fail("rect 必须是坐标对象"))?;
            for (coord, coordinate) in coordinates {
                if !["x", "y", "width", "height"].contains(&coord.as_str()) {
                    return Err(fail(format!("未知坐标 {coord}")));
                }
                current[key][coord] = coordinate.clone();
            }
        } else {
            current[key] = value.clone();
        }
    }
    Ok(())
}

fn new_value(target: Target, input: Option<Value>) -> AppResult<Value> {
    let input = input
        .and_then(|mut value| value.as_object_mut().map(std::mem::take))
        .ok_or_else(|| fail("add 需要 value 对象"))?;
    let mut value = match target {
        Target::Page => json!({"title":"新页","hook":"","panels":[]}),
        Target::Panel => {
            json!({"purpose":"","description":"","shot":"medium","castIds":[],"bubbles":[]})
        }
        Target::Bubble => {
            json!({"kind":"speech","speaker":"","text":"","fontSize":26,"tailX":0.5,"tailY":0.5})
        }
        Target::Cast => json!({"appearance":"","outfit":""}),
        Target::Episode => return Err(fail("新建一话时使用 title")),
    };
    for (key, input) in input {
        if (matches!(target, Target::Page) && key == "panels")
            || (matches!(target, Target::Panel) && key == "bubbles")
        {
            let child = if key == "panels" {
                Target::Panel
            } else {
                Target::Bubble
            };
            let items = input
                .as_array()
                .ok_or_else(|| fail(format!("{key} 必须是数组")))?;
            value[key] = Value::Array(
                items
                    .iter()
                    .map(|item| new_value(child, Some(item.clone())))
                    .collect::<AppResult<_>>()?,
            );
        } else if target.fields().contains(&key.as_str()) {
            value[key] = input;
        } else {
            return Err(fail(format!("新增对象不支持字段 {key}")));
        }
    }
    value["id"] = json!(uuid::Uuid::new_v4().to_string());
    Ok(value)
}

fn perform(doc: &mut Value, edit: Edit) -> AppResult<()> {
    if matches!(edit.target, Target::Episode) {
        if !matches!(edit.action, Action::Edit) {
            return Err(fail("一话可新建或修改基础资料"));
        }
        let prior = doc["readingDirection"].clone();
        patch(edit.target, doc, edit.value)?;
        if prior != doc["readingDirection"] {
            for page in list(doc, "pages")? {
                page["layoutReviewed"] = json!(false);
            }
        }
        return Ok(());
    }
    let parent = match edit.target {
        Target::Panel | Target::Bubble => {
            let pages = list(doc, "pages")?;
            let page = index(pages, edit.page_id.as_deref())?;
            let page = &mut pages[page];
            let changes_layout = !matches!(edit.action, Action::Edit)
                || edit
                    .value
                    .as_ref()
                    .and_then(Value::as_object)
                    .is_some_and(|fields| {
                        fields.keys().any(|field| match edit.target {
                            Target::Panel => ["rect", "shape", "corners"].contains(&field.as_str()),
                            Target::Bubble => [
                                "rect", "style", "kind", "fontSize", "vertical", "tailX", "tailY",
                            ]
                            .contains(&field.as_str()),
                            _ => false,
                        })
                    });
            if changes_layout {
                page["layoutReviewed"] = json!(false);
            }
            if matches!(edit.target, Target::Bubble) {
                let panels = list(page, "panels")?;
                let panel = index(panels, edit.panel_id.as_deref())?;
                &mut panels[panel]
            } else {
                page
            }
        }
        _ => doc,
    };
    let items = list(parent, edit.target.collection())?;
    match edit.action {
        Action::Add => items.push(new_value(edit.target, edit.value)?),
        Action::Edit => {
            let i = index(items, edit.id.as_deref())?;
            patch(edit.target, &mut items[i], edit.value)?;
        }
        Action::Remove => {
            let i = index(items, edit.id.as_deref())?;
            let removed = items.remove(i);
            if matches!(edit.target, Target::Cast) {
                for page in list(doc, "pages")? {
                    for panel in list(page, "panels")? {
                        list(panel, "castIds")?.retain(|id| *id != removed["id"]);
                    }
                }
            }
        }
        Action::Reorder => {
            let order = edit
                .ids
                .ok_or_else(|| fail("reorder 需要完整的 ids 顺序"))?;
            let unique = order.iter().collect::<std::collections::HashSet<_>>();
            if unique.len() != order.len() || order.len() != items.len() {
                return Err(fail("排序必须包含所有现有 ID，且不能重复"));
            }
            *items = order
                .iter()
                .map(|id| Ok(items[index(items, Some(id))?].clone()))
                .collect::<AppResult<_>>()?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edit_layout_is_versioned_atomic_and_preserves_unedited_dialogue() {
        let temp = tempfile::tempdir().unwrap();
        let project = crate::project::create(&crate::domain::CreateProjectInput {
            name: "漫画托管".into(),
            root_path: temp.path().to_string_lossy().into_owned(),
            mode: "idea".into(),
            writing_language: None,
        })
        .unwrap();
        let conn = &project.conn;
        let pid = &project.summary.id;
        let first = edit(conn, pid, &json!({"title":"夜车","operations":[
            {"action":"add","target":"page","value":{"layoutReviewed":true,"panels":[{
                "rect":{"x":0.04,"y":0.04,"width":0.92,"height":0.92},
                "description":"进站","bubbles":[{"text":"车来了。","rect":{"x":0.15,"y":0.15,"width":0.25,"height":0.2}}]
            }]}}
        ]}), "run", false).unwrap();
        let page = &first.pages[0];
        let panel = &page.panels[0];
        let bubble = &panel.bubbles[0];
        let operations = json!([
            {"action":"edit","target":"panel","pageId":page.id,"id":panel.id,"value":{"corners":[[0,0],[1,0.1],[1,1],[0,1]]}},
            {"action":"edit","target":"bubble","pageId":page.id,"panelId":panel.id,"id":bubble.id,"value":{"style":"whisper","rect":{"x":0.17}}}
        ]);
        let doc = edit(
            conn,
            pid,
            &json!({"episodeId":first.id,"baseRevision":first.revision,"operations":operations}),
            "run",
            false,
        )
        .unwrap();
        let updated = &doc.pages[0].panels[0];
        assert_eq!(updated.id, panel.id);
        assert!(updated.corners.is_some());
        assert!(!doc.pages[0].layout_reviewed);
        assert_eq!(updated.bubbles[0].text, bubble.text);
        assert_eq!(updated.bubbles[0].rect.width, bubble.rect.width);
        assert_eq!(
            updated.bubbles[0].style,
            Some(crate::domain::ComicBubbleStyle::Whisper)
        );

        let remove = json!({"action":"remove","target":"page","id":page.id});
        assert!(edit(
            conn,
            pid,
            &json!({"episodeId":first.id,"baseRevision":first.revision,"operations":[remove]}),
            "run",
            true
        )
        .is_err());
        assert!(edit(
            conn,
            pid,
            &json!({"episodeId":doc.id,"baseRevision":doc.revision,"operations":[remove]}),
            "run",
            false
        )
        .is_err());
        assert!(edit(conn, pid, &json!({"episodeId":doc.id,"baseRevision":doc.revision,"operations":[remove,{"action":"edit","target":"episode","value":{"title":""}}]}), "run", true).is_err());
        let still_saved = comic::get(conn, pid, &doc.id).unwrap();
        assert_eq!(still_saved.revision, doc.revision);
        assert_eq!(still_saved.pages[0].id, page.id);
        let deleted = edit(
            conn,
            pid,
            &json!({"episodeId":doc.id,"baseRevision":doc.revision,"operations":[remove]}),
            "run",
            true,
        )
        .unwrap();
        assert!(deleted.pages.is_empty());
    }

    #[test]
    fn managed_images_must_stay_inside_the_project() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("project");
        std::fs::create_dir(&root).unwrap();
        std::fs::write(root.join("art.png"), b"local").unwrap();
        let outside = temp.path().join("other.png");
        std::fs::write(&outside, b"outside").unwrap();
        assert!(image_path(&root, "art.png").is_ok());
        assert!(image_path(&root, "../other.png").is_err());
        assert!(image_path(&root, &outside.to_string_lossy()).is_err());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(outside, root.join("link.png")).unwrap();
            assert!(image_path(&root, "link.png").is_err());
        }
    }
}

pub(crate) fn edit(
    conn: &Connection,
    pid: &str,
    args: &Value,
    run: &str,
    allow_removals: bool,
) -> AppResult<ComicEpisode> {
    let input: Input =
        serde_json::from_value(args.clone()).map_err(|e| fail(format!("漫画编辑参数无效：{e}")))?;
    if input.operations.len() > 80 {
        return Err(fail("一次最多执行 80 项漫画编辑"));
    }
    if !allow_removals
        && input
            .operations
            .iter()
            .any(|op| matches!(op.action, Action::Remove))
    {
        return Err(fail("本轮未获删除授权，请由作者勾选「允许删除」后重新发送"));
    }
    let tx = conn.unchecked_transaction()?;
    let mut doc = match input.episode_id {
        Some(id) => {
            let episode = comic::get(&tx, pid, &id)?;
            if input.base_revision != Some(episode.revision) {
                return Err(fail("漫画话已更新，请先重新读取当前 revision"));
            }
            if input.operations.is_empty() {
                return Err(fail("请提供要修改的 operations"));
            }
            serde_json::to_value(episode)?
        }
        None => {
            json!({"title":input.title.ok_or_else(|| fail("新建漫画话需要 title"))?,"style":"","script":"","readingDirection":"rtl","cast":[],"pages":[]})
        }
    };
    let prior: ComicEpisode = serde_json::from_value(doc.clone())?;
    for op in input.operations {
        perform(&mut doc, op)?;
    }
    let episode: ComicEpisode =
        serde_json::from_value(doc).map_err(|e| fail(format!("漫画内容格式无效：{e}")))?;
    validate_new_links(&tx, pid, &prior, &episode)?;
    let saved = comic::save(&tx, pid, &episode)?;
    tx.execute(
        "INSERT INTO audit_log(id,project_id,action,subject,detail,created_at) VALUES(?1,?2,'comic_agent_edit',?3,?4,?5)",
        params![uuid::Uuid::new_v4().to_string(), pid, saved.id, json!({"runId":run,"revision":saved.revision}).to_string(), crate::now()],
    )?;
    tx.commit()?;
    Ok(saved)
}

fn validate_new_links(
    conn: &Connection,
    pid: &str,
    prior: &ComicEpisode,
    next: &ComicEpisode,
) -> AppResult<()> {
    let new_outline = next
        .outline_id
        .as_ref()
        .filter(|_| next.outline_id != prior.outline_id);
    let new_refs = next
        .references
        .iter()
        .filter(|r| !prior.references.contains(r))
        .collect::<Vec<_>>();
    let new_cast = next
        .cast
        .iter()
        .filter_map(|cast| {
            cast.source_character_id.as_ref().filter(|id| {
                !prior
                    .cast
                    .iter()
                    .any(|c| c.id == cast.id && c.source_character_id.as_ref() == Some(*id))
            })
        })
        .collect::<Vec<_>>();
    if new_outline.is_none() && new_refs.is_empty() && new_cast.is_empty() {
        return Ok(());
    }
    let sources = crate::comic_sources::catalog(conn, pid)?;
    if new_outline.is_some_and(|id| !sources.chapters.iter().any(|c| &c.id == id))
        || new_refs
            .iter()
            .any(|r| !sources.references.iter().any(|s| &s.reference == *r))
        || new_cast
            .iter()
            .any(|id| !sources.characters.iter().any(|c| &c.id == *id))
    {
        return Err(fail(
            "引用的章纲、资料或人物不在可选列表，请先用 sources 查询",
        ));
    }
    Ok(())
}

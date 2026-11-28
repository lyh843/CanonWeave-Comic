use rusqlite::Connection;
use serde_json::{json, Value};

use crate::{
    domain::*,
    error::{AppError, AppResult},
};

fn excerpt(text: &str, limit: usize) -> String {
    let mut chars = text.trim().chars();
    let mut result: String = chars.by_ref().take(limit).collect();
    if chars.next().is_some() {
        result.push('…');
    }
    result
}

fn chapter_is_available(node: &OutlineNode, branch: Option<&str>) -> bool {
    node.level == "chapter"
        && node.status == "confirmed"
        && (node.branch_id.is_none() || node.branch_id.as_deref() == branch)
}

fn chapter_script(node: &OutlineNode) -> String {
    [
        ("情节目标", &node.goal),
        ("核心冲突", &node.conflict),
        ("危机抉择", &node.crisis),
        ("转折", &node.turn),
        ("价值转变", &node.value_shift),
        ("情节结果", &node.payoff),
        ("读者在本章得知", &node.reveal),
        ("章末钩子", &node.hook),
    ]
    .into_iter()
    .filter(|(_, text)| !text.trim().is_empty())
    .map(|(label, text)| format!("{label}：{}", excerpt(text, 800)))
    .collect::<Vec<_>>()
    .join("\n")
}

fn reference(
    kind: ComicReferenceKind,
    id: String,
    title: String,
    summary: String,
) -> ComicReferenceOption {
    ComicReferenceOption {
        reference: ComicReference { kind, id },
        title,
        summary,
    }
}

fn references(
    conn: &Connection,
    pid: &str,
    branch: Option<&str>,
) -> AppResult<Vec<ComicReferenceOption>> {
    use ComicReferenceKind::*;
    let mut refs = Vec::new();
    for item in crate::knowledge::entries(conn, pid, None)? {
        if item.status == "confirmed" {
            let fields = item
                .fields
                .as_object()
                .filter(|fields| !fields.is_empty())
                .map(|fields| excerpt(&serde_json::to_string(fields).unwrap_or_default(), 600))
                .unwrap_or_default();
            refs.push(reference(
                Knowledge,
                item.id,
                format!("[{}] {}", item.domain_name, item.name),
                [excerpt(&item.summary, 600), fields]
                    .into_iter()
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join("\n"),
            ));
        }
    }
    for item in crate::promises::list(conn, pid)? {
        if item.state != "abandoned" {
            refs.push(reference(
                Promise,
                item.id,
                item.title,
                format!(
                    "状态：{}；兑现时机：{}；兑现条件：{}",
                    item.state,
                    excerpt(&item.target_window, 200),
                    excerpt(&item.payoff_contract, 600)
                ),
            ));
        }
    }
    for item in crate::branches::timeline(conn, pid, branch)? {
        if item.kind == "event" {
            refs.push(reference(
                Event,
                item.id,
                item.label,
                format!(
                    "故事时间：{}；读者知晓时间：{}；前因与结果：{}",
                    excerpt(&item.story_time, 120),
                    excerpt(&item.reveal_time, 120),
                    excerpt(&item.detail, 600)
                ),
            ));
        }
    }
    Ok(refs)
}

pub fn catalog(conn: &Connection, pid: &str) -> AppResult<ComicProjectSources> {
    let branch = crate::branches::current(conn, pid)?;
    let chapters = crate::outline::list(conn, pid)?
        .into_iter()
        .filter(|node| chapter_is_available(node, branch.as_deref()))
        .map(|node| ComicChapterSource {
            label: format!("第 {} 章 · {}", node.order_no, node.title),
            script: chapter_script(&node),
            id: node.id,
            title: excerpt(&node.title, 200),
        })
        .collect();
    let characters = crate::entities::list(conn, pid, Some("character"))?
        .into_iter()
        .filter(|item| item.status == "confirmed")
        .collect();
    Ok(ComicProjectSources {
        chapters,
        characters,
        references: references(conn, pid, branch.as_deref())?,
    })
}

pub fn storyboard_context(conn: &Connection, pid: &str, doc: &ComicEpisode) -> AppResult<Value> {
    let branch = crate::branches::current(conn, pid)?;
    let chapter = doc
        .outline_id
        .as_ref()
        .map(|id| {
            let chapter = crate::outline::get(conn, pid, id)?;
            if !chapter_is_available(&chapter, branch.as_deref()) {
                return Err(AppError::Message(
                    "关联的章纲不在当前分支或尚未确认，请在本话脚本中重新选择".into(),
                ));
            }
            Ok(chapter)
        })
        .transpose()?;
    let mut cast = Vec::new();
    if !doc.cast.is_empty() {
        for character in crate::entities::characters(conn, pid)? {
            if character.entity.status != "confirmed" {
                continue;
            }
            if let Some(profile) = doc.cast.iter().find(|profile| {
                profile.source_character_id.as_deref() == Some(&character.entity.id)
            }) {
                cast.push(json!({"castId": profile.id, "bubbleSpeaker": profile.name,
                    "projectName": character.entity.canonical_name, "aliases": character.entity.aliases.iter().take(8).map(|alias| excerpt(alias, 80)).collect::<Vec<_>>(),
                    "description": excerpt(&character.entity.description, 800), "desire": excerpt(&character.desire, 300),
                    "fear": excerpt(&character.fear, 300), "voiceAnchor": excerpt(&character.voice_anchor, 400),
                    "taboo": character.taboo.iter().take(8).map(|taboo| excerpt(taboo, 120)).collect::<Vec<_>>() }));
            }
        }
    }
    let options = if doc.references.is_empty() {
        Vec::new()
    } else {
        references(conn, pid, branch.as_deref())?
    };
    let selected_refs = doc
        .references
        .iter()
        .map(|selected| {
            options
                .iter()
                .find(|option| &option.reference == selected)
                .ok_or_else(|| {
                    AppError::Message(
                        "本话引用的部分项目资料已不可用，请在「本话资料」中移除或重新选择".into(),
                    )
                })
        })
        .collect::<AppResult<Vec<_>>>()?;
    build_context(conn, pid, chapter.as_ref(), cast, &selected_refs)
}

fn build_context(
    conn: &Connection,
    pid: &str,
    chapter: Option<&OutlineNode>,
    cast: Vec<Value>,
    refs: &[&ComicReferenceOption],
) -> AppResult<Value> {
    let mut beats = Vec::new();
    let mut threads = Vec::new();
    if let Some(chapter) = chapter {
        if !chapter.logic_node_ids.is_empty() {
            if let Some(view) = crate::blueprint::current(conn, pid)? {
                beats = view.nodes.iter().filter(|node| chapter.logic_node_ids.contains(&node.id))
                    .take(12).map(|node| json!({"title": node.title, "cause": excerpt(&node.cause, 300),
                        "choice": excerpt(&node.choice, 300), "outcome": excerpt(&node.outcome, 300),
                        "knowledgeChange": excerpt(&node.knowledge_change, 300)})).collect();
            }
        }
        threads = crate::craft::threads(conn, pid)?.into_iter().filter(|thread| thread.status != "dropped"
            && [thread.open_chapter, thread.close_chapter].contains(&Some(chapter.order_no)))
            .take(12).map(|thread| json!({"title": thread.title, "question": excerpt(&thread.question, 300),
                "opensHere": thread.open_chapter == Some(chapter.order_no), "closesHere": thread.close_chapter == Some(chapter.order_no)})).collect();
    }
    Ok(
        json!({"authorGuide": crate::craft::guide(conn, pid)?.content,
        "linkedChapter": chapter.map(|node| json!({"number": node.order_no, "title": node.title,
            "outline": chapter_script(node), "hook": excerpt(&node.hook, 800),
            "presentationMode": excerpt(&node.presentation_mode, 200), "narrativeFunction": excerpt(&node.narrative_function, 300)})),
        "chapterBeats": beats, "chapterThreads": threads, "linkedCharacters": cast, "selectedReferences": refs}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_episode_resolves_current_sources_and_rejects_a_foreign_branch() {
        let temp = tempfile::tempdir().unwrap();
        let project_path = temp.path().join("story");
        let mut project = crate::project::create(&CreateProjectInput {
            name: "未来的信".into(),
            root_path: project_path.to_string_lossy().into_owned(),
            mode: "idea".into(),
            writing_language: None,
        })
        .unwrap();
        let pid = project.summary.id.clone();
        let branch = crate::branches::current(&project.conn, &pid).unwrap();
        let nodes = crate::outline::insert_generated(
            &mut project.conn,
            &pid,
            &[
                json!({"title":"明日信封", "conflict":"信封写着还未到来的日期"}),
                json!({"title":"不应提前揭示的后续", "conflict":"列车实际驶向昨日"}),
            ],
            branch.as_deref(),
        )
        .unwrap();
        let chapter = &nodes[0].id;
        crate::outline::confirm(&mut project.conn, &pid, &[chapter.clone()]).unwrap();
        let outline_input = OutlineUpdateInput {
            id: chapter.clone(),
            title: "明日信封".into(),
            goal: "辨认信件来历".into(),
            conflict: "信封写着还未到来的日期".into(),
            turn: "摸到湿车票".into(),
            payoff: "失去对时钟的信任".into(),
            value_shift: None,
            crisis: None,
            hook: Some("空轨尽头亮起车灯".into()),
            reveal: None,
        };
        crate::outline::update(&project.conn, &pid, &outline_input).unwrap();
        let person: CharacterInput = serde_json::from_value(json!({"canonicalName":"林澈", "aliases":["邮差"],
            "description":"从不拆别人的信", "desire":"找出邮戳来历", "need":"", "fear":"", "flaw":"",
            "values":[], "secret":"不应发送的角色秘密", "taboo":[], "voiceAnchor":"问话简短，不直接说害怕"})).unwrap();
        let person = crate::entities::save_character(&mut project.conn, &pid, &person).unwrap();
        let promise = crate::promises::save(
            &project.conn,
            &pid,
            &PromiseInput {
                id: None,
                title: "焦黑车票".into(),
                target_window: "第三章".into(),
                payoff_contract: "票面反光后才能读出站名".into(),
            },
        )
        .unwrap();
        crate::promises::save(
            &project.conn,
            &pid,
            &PromiseInput {
                id: None,
                title: "未引用的幕后伏笔".into(),
                target_window: "末章".into(),
                payoff_contract: String::new(),
            },
        )
        .unwrap();
        let sources = catalog(&project.conn, &pid).unwrap();
        assert_eq!(sources.chapters.len(), 1);
        assert!(sources.chapters[0].script.contains("空轨尽头亮起车灯"));
        let doc: ComicEpisode = serde_json::from_value(json!({"title":"明日信封", "script":sources.chapters[0].script,
            "readingDirection":"rtl", "style":"黑白漫画", "outlineId":chapter, "pages":[],
            "cast":[{"id":"lin-card", "name":"邮差", "appearance":"短发", "outfit":"雨衣", "sourceCharacterId":person.entity.id}],
            "references":[{"kind":"promise", "id":promise.id}]})).unwrap();
        let doc = crate::comic::save(&project.conn, &pid, &doc).unwrap();
        drop(project);
        let project = crate::project::open(&project_path).unwrap();
        let doc = crate::comic::get(&project.conn, &pid, &doc.id).unwrap();
        let context = storyboard_context(&project.conn, &pid, &doc).unwrap();
        assert_eq!(context["linkedChapter"]["hook"], "空轨尽头亮起车灯");
        assert_eq!(context["linkedCharacters"][0]["castId"], "lin-card");
        assert_eq!(
            context["linkedCharacters"][0]["voiceAnchor"],
            "问话简短，不直接说害怕"
        );
        assert_eq!(context["selectedReferences"].as_array().unwrap().len(), 1);
        assert_eq!(context["selectedReferences"][0]["title"], "焦黑车票");
        assert!(!context.to_string().contains("不应发送的角色秘密"));
        crate::branches::create(&project.conn, &pid, "另一个分支", None).unwrap();
        assert!(catalog(&project.conn, &pid).unwrap().chapters.is_empty());
        assert!(storyboard_context(&project.conn, &pid, &doc)
            .unwrap_err()
            .to_string()
            .contains("当前分支"));
    }
}

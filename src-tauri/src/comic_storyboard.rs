//! Plans and validates proposed comic pages without accessing project storage.

use crate::{
    comic,
    domain::{ComicEpisode, ComicPage},
    llm::{self, ChatTurn, LlmClient},
};

pub(crate) const MAX_APPEND_PAGES: i32 = 12;

pub(crate) async fn generate_pages(
    client: &LlmClient,
    mut storyboard: ComicEpisode,
    total: usize,
    context: &serde_json::Value,
    instruction: &str,
    finish_episode: Option<bool>,
) -> Result<Vec<ComicPage>, String> {
    let example = serde_json::json!({"pages":[{"title":"开场","hook":"翻页悬念","panels":[{"purpose":"建立悬念","shot":"wide","description":"具体画面、动作与表情","castIds":[],"rect":{"x":0.04,"y":0.04,"width":0.92,"height":0.42},"bubbles":[{"kind":"speech","speaker":"","text":"简短对白","rect":{"x":0.1,"y":0.1,"width":0.25,"height":0.1},"fontSize":26,"vertical":false,"tailX":0.3,"tailY":0.3}]}]}]});
    let initial_pages = storyboard.pages.len();
    let schedule = storyboard_batches(total);
    let history = storyboard
        .pages
        .iter()
        .map(|page| (&page.title, &page.hook))
        .collect::<Vec<_>>();
    let history = serde_json::to_string(&history).map_err(|e| e.to_string())?;
    let previous_pages = std::mem::take(&mut storyboard.pages);
    let setup = serde_json::to_string(&storyboard).map_err(|e| e.to_string())?;
    let mut tail = previous_pages[previous_pages.len().saturating_sub(2)..].to_vec();

    let plan = if schedule.len() > 1 {
        let messages = [
            ChatTurn::system(format!(
                "你是漫画分镜策划。为连续追加的 {total} 页制定节奏。输出 JSON {{\"beats\":[\"每页主要动作、出场人物、揭示和翻页点\"]}}，恰好 {total} 条，保持剧本的因果、服装与道具连续。{}",
                storyboard_pacing(finish_episode),
            )),
            ChatTurn::user(format!(
                "本话资料：{setup}\n已确认页的标题与钩子：{history}\n最近成页：{}\n章纲与证据：{context}\n作者要求：{instruction}",
                serde_json::to_string(&tail).map_err(|e| e.to_string())?,
            )),
        ];
        storyboard_response(client, &messages, 3600, |raw| {
            let beats: Vec<String> = serde_json::from_value(raw["beats"].clone())
                .map_err(|_| "页纲格式无效".to_string())?;
            if beats.len() != total || beats.iter().any(|beat| beat.trim().is_empty()) {
                return Err(format!("页纲需要 {total} 条非空节拍"));
            }
            Ok(beats)
        })
        .await
        .map_err(|error| format!("生成全批页纲失败：{error}"))?
    } else {
        Vec::new()
    };

    let mut offset = 0;
    let mut generated = Vec::with_capacity(total);
    for count in schedule {
        let end = offset + count;
        let first_page = initial_pages + offset + 1;
        let last_page = initial_pages + end;
        let pacing = storyboard_pacing(if end == total {
            finish_episode
        } else {
            Some(false)
        });
        let beats = if plan.is_empty() {
            String::new()
        } else {
            format!(
                "\n本批预定节拍（按顺序逐页实现）：{}",
                serde_json::to_string(&plan[offset..end]).map_err(|e| e.to_string())?
            )
        };
        let continuity = if plan.is_empty() {
            &previous_pages
        } else {
            &tail
        };
        let messages = [
            ChatTurn::system(format!(
                "你是漫画编剧和分镜师。输出严格 JSON，格式参考：{example}。恰好输出 {count} 页，对应第 {first_page}–{last_page} 页。仅输出该页段。{pacing}\n\
                 每格一个可画动作，按本话阅读方向排列 panels，rect 和尾巴坐标按整页 0–1 归一化，格子不重叠并留白边。\n\
                 castIds 只能引用本话角色视觉档案的 ID。气泡说话人用档案姓名。对白简短，给气泡留空间，画面描述不要要求生成文字。\n\
                 遵守作者守则、脚本、章纲与证据，保持出场人物、服装、伤痕和道具状态连续。伏笔按时机揭示。不要返回 selectedRenderId、revision 或图片路径。"
            )),
            ChatTurn::user(format!(
                "本话资料：{setup}\n已确认页的标题与钩子：{history}\n最近页面（从这里续接）：{}\n章纲与证据：{context}\n作者要求：{instruction}{beats}",
                serde_json::to_string(continuity).map_err(|e| e.to_string())?,
            )),
        ];
        let pages = storyboard_response(client, &messages, 12000, |raw| {
            let pages = storyboard_pages(raw, count)?;
            let mut segment = storyboard.clone();
            segment.pages = pages;
            comic::normalize(&mut segment);
            comic::validate(&segment).map_err(|e| e.to_string())?;
            Ok(segment.pages)
        })
        .await
        .map_err(|error| format!("第 {first_page}–{last_page} 页生成失败：{error}"))?;
        generated.extend(pages);
        tail = generated[generated.len().saturating_sub(2)..].to_vec();
        offset = end;
    }
    Ok(generated)
}

fn storyboard_batches(total: usize) -> Vec<usize> {
    let batches = total.div_ceil(4);
    (0..batches)
        .map(|index| total / batches + usize::from(index < total % batches))
        .collect()
}

fn storyboard_pacing(finish: Option<bool>) -> &'static str {
    match finish {
        Some(true) => "推进到本话结尾。若章纲有章末钩子，在这一段的末页用画面呈现。",
        Some(false) => "保留续接空间。后续仍有剧情，保持当前节点所需的揭示顺序。",
        None => "按作者要求推进，仅在写到话末时呈现章末钩子。",
    }
}

fn storyboard_pages(raw: serde_json::Value, expected: usize) -> Result<Vec<ComicPage>, String> {
    let mut pages: Vec<ComicPage> =
        serde_json::from_value(raw["pages"].clone()).map_err(|e| format!("分镜格式无效：{e}"))?;
    if pages.len() != expected
        || pages.iter().any(|page| {
            page.panels.is_empty()
                || page
                    .panels
                    .iter()
                    .any(|panel| panel.description.trim().is_empty())
        })
    {
        return Err(format!(
            "需要 {expected} 页，每页至少一格，每格须有画面描述"
        ));
    }
    for page in &mut pages {
        page.id.clear();
        page.layout_reviewed = false;
        for panel in &mut page.panels {
            panel.id.clear();
            panel.selected_render_id = None;
            for bubble in &mut panel.bubbles {
                bubble.id.clear();
            }
        }
    }
    Ok(pages)
}

async fn storyboard_response<T>(
    client: &LlmClient,
    messages: &[ChatTurn],
    max_tokens: i32,
    validate: impl Fn(serde_json::Value) -> Result<T, String>,
) -> Result<T, String> {
    let mut messages = messages.to_vec();
    for attempt in 0..2 {
        let raw = match client.complete_streaming(&messages, max_tokens).await {
            Ok(raw) => raw,
            Err(error) => {
                let error = error.to_string();
                if attempt == 0 && llm::is_transient_model_error(&error) {
                    tokio::time::sleep(std::time::Duration::from_secs(1)).await;
                    continue;
                }
                return Err(error);
            }
        };
        match llm::parse_json_loose(&raw)
            .map_err(|e| e.to_string())
            .and_then(&validate)
        {
            Ok(value) => return Ok(value),
            Err(error) if attempt == 0 => messages.push(ChatTurn::user(format!(
                "上次输出校验失败：{error}。请重新生成本段，严格返回完整 JSON。"
            ))),
            Err(error) => return Err(error),
        }
    }
    unreachable!()
}

#[cfg(test)]
mod storyboard_tests {
    use super::*;

    #[test]
    fn ten_page_request_is_split_into_contiguous_segments() {
        assert_eq!(storyboard_batches(10), [4, 3, 3]);
        for total in 1..=12 {
            let batches = storyboard_batches(total);
            assert_eq!(batches.iter().sum::<usize>(), total);
            assert!(batches.iter().all(|count| (1..=4).contains(count)));
        }
    }

    #[test]
    fn generated_segment_rejects_incomplete_pages_and_strips_render_ids() {
        let raw = serde_json::json!({"pages": [{
            "id": "model-page", "title": "门外", "hook": "灯灭了", "panels": [{
                "id": "model-panel", "purpose": "进入暗处", "shot": "wide",
                "description": "两人推开门", "selectedRenderId": "model-render",
                "rect": {"x": 0.05, "y": 0.05, "width": 0.9, "height": 0.4}
            }]
        }]});
        assert!(storyboard_pages(raw.clone(), 2).is_err());
        let pages = storyboard_pages(raw, 1).unwrap();
        assert!(pages[0].id.is_empty());
        assert!(pages[0].panels[0].id.is_empty());
        assert!(pages[0].panels[0].selected_render_id.is_none());
    }
}

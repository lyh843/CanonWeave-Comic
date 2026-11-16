use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ComicImageConfig {
    pub base_url: String,
    pub model: String,
    pub size: String,
    pub has_api_key: bool,
}

impl Default for ComicImageConfig {
    fn default() -> Self {
        Self {
            base_url: String::new(),
            model: "qwen-image-3.0-pro".into(),
            size: "1024x1024".into(),
            has_api_key: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ComicImageConfigInput {
    pub base_url: String,
    pub model: String,
    pub size: String,
    pub api_key: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ComicRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ComicCast {
    pub id: String,
    pub name: String,
    pub appearance: String,
    pub outfit: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ComicBubble {
    #[serde(default)]
    pub id: String,
    pub kind: String,
    pub speaker: String,
    pub text: String,
    pub rect: ComicRect,
    pub font_size: f64,
    #[serde(default)]
    pub vertical: bool,
    pub tail_x: f64,
    pub tail_y: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ComicPanel {
    #[serde(default)]
    pub id: String,
    pub purpose: String,
    pub shot: String,
    pub description: String,
    #[serde(default)]
    pub cast_ids: Vec<String>,
    pub rect: ComicRect,
    #[serde(default = "center")]
    pub crop_x: f64,
    #[serde(default = "center")]
    pub crop_y: f64,
    #[serde(default = "one")]
    pub zoom: f64,
    #[serde(default)]
    pub bubbles: Vec<ComicBubble>,
    #[serde(default)]
    pub selected_render_id: Option<String>,
}

fn center() -> f64 {
    0.5
}
fn one() -> f64 {
    1.0
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ComicPage {
    #[serde(default)]
    pub id: String,
    pub title: String,
    pub hook: String,
    pub panels: Vec<ComicPanel>,
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ComicEpisode {
    #[serde(default)]
    pub id: String,
    pub title: String,
    pub script: String,
    pub style: String,
    pub reading_direction: String,
    #[serde(default)]
    pub cast: Vec<ComicCast>,
    pub pages: Vec<ComicPage>,
    #[serde(default)]
    pub revision: i32,
    #[serde(default)]
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ComicRender {
    pub id: String,
    pub episode_id: String,
    pub panel_id: String,
    pub status: String,
    pub input_hash: String,
    pub model: String,
    pub candidate_id: Option<String>,
    pub review_status: Option<String>,
    pub error: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ComicCheck {
    pub severity: String,
    pub page_id: String,
    pub panel_id: String,
    pub message: String,
}

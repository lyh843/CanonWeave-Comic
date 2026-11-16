use tauri::State;

use crate::{
    domain::{EmbeddingCredentials, ModelConfig, ModelConfigInput, ModelTestResult},
    error::IpcResult,
    model,
    state::AppState,
};

#[tauri::command]
#[specta::specta]
pub fn model_get(state: State<'_, AppState>) -> ModelConfig {
    // 只返回非机密的“已保存密钥”标记；真正读取钥匙串留到第一次调用模型时，启动不弹授权框。
    state.model_store.load()
}

#[tauri::command]
#[specta::specta]
pub fn model_save(state: State<'_, AppState>, input: ModelConfigInput) -> IpcResult<ModelConfig> {
    let updated_key = input
        .api_key
        .as_deref()
        .map(str::trim)
        .filter(|key| !key.is_empty())
        .map(str::to_owned);
    let config = state.model_store.save(&input).map_err(|e| e.to_string())?;
    if let Some(key) = updated_key {
        state.api_keys.set(key).map_err(|e| e.to_string())?;
    }
    if let Ok(mut guard) = state.model.lock() {
        *guard = config.clone();
    }
    Ok(config)
}

#[tauri::command]
#[specta::specta]
pub async fn model_test(state: State<'_, AppState>) -> IpcResult<ModelTestResult> {
    let config = state.model_store.load();
    let key = state.api_key().map_err(|e| e.to_string())?;
    Ok(model::test_connection(&config, key.as_deref()).await)
}

#[tauri::command]
#[specta::specta]
pub fn embedding_credentials_get(state: State<'_, AppState>) -> IpcResult<EmbeddingCredentials> {
    state
        .model_store
        .embedding_credentials()
        .map_err(|e| e.to_string())
}

#[tauri::command]
#[specta::specta]
pub fn embedding_credentials_save(
    state: State<'_, AppState>,
    use_text_key: bool,
    api_key: Option<String>,
) -> IpcResult<EmbeddingCredentials> {
    let config = state
        .model_store
        .save_embedding_credentials(use_text_key, api_key.as_deref())
        .map_err(|e| e.to_string())?;
    if let Some(key) = api_key
        .map(|key| key.trim().to_owned())
        .filter(|key| !key.is_empty())
    {
        state.embedding_keys.set(key).map_err(|e| e.to_string())?;
    }
    Ok(config)
}

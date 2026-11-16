use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::json;

use crate::{
    domain::{EmbeddingCredentials, ModelConfig, ModelConfigInput, ModelTestResult},
    error::{AppError, AppResult},
};

pub(crate) const KEYRING_SERVICE: &str = "com.canonweave.app";
pub(crate) const TEXT_KEY_ACCOUNT: &str = "openai-compatible-api-key";
pub(crate) const EMBEDDING_KEY_ACCOUNT: &str = "embedding-api-key";
pub(crate) const IMAGE_KEY_ACCOUNT: &str = "comic-image-api-key";
const CONFIG_FILE: &str = "model.json";

#[derive(Default)]
struct ApiKeyCacheState {
    loaded: bool,
    value: Option<String>,
}

pub struct ApiKeyCache {
    state: Mutex<ApiKeyCacheState>,
    account: &'static str,
}

impl Default for ApiKeyCache {
    fn default() -> Self {
        Self::for_account(TEXT_KEY_ACCOUNT)
    }
}

impl ApiKeyCache {
    pub fn for_account(account: &'static str) -> Self {
        Self {
            state: Mutex::new(ApiKeyCacheState::default()),
            account,
        }
    }
    pub fn get(&self) -> AppResult<Option<String>> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| AppError::Message("API Key 缓存锁已损坏".into()))?;
        if !state.loaded {
            state.value = load_api_key_for(self.account)?;
            state.loaded = true;
        }
        Ok(state.value.clone())
    }

    pub fn set(&self, key: String) -> AppResult<()> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| AppError::Message("API Key 缓存锁已损坏".into()))?;
        state.value = Some(key);
        state.loaded = true;
        Ok(())
    }
}

pub struct ModelStore {
    path: PathBuf,
}

impl ModelStore {
    pub fn embedding_credentials(&self) -> AppResult<EmbeddingCredentials> {
        match std::fs::read_to_string(self.path.with_file_name("embedding-key.json")) {
            Ok(raw) => serde_json::from_str(&raw).map_err(|_| {
                AppError::Message("Embedding 凭据配置损坏，请在模型与 API 中重新保存".into())
            }),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                Ok(EmbeddingCredentials::default())
            }
            Err(error) => Err(error.into()),
        }
    }

    pub fn save_embedding_credentials(
        &self,
        use_text_key: bool,
        api_key: Option<&str>,
    ) -> AppResult<EmbeddingCredentials> {
        let mut config = self.embedding_credentials().unwrap_or_default();
        if let Some(key) = api_key.map(str::trim).filter(|key| !key.is_empty()) {
            save_api_key_for(EMBEDDING_KEY_ACCOUNT, key)?;
            config.has_api_key = true;
        }
        config.use_text_key = use_text_key;
        let path = self.path.with_file_name("embedding-key.json");
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(&config)?)?;
        std::fs::rename(tmp, path)?;
        Ok(config)
    }
    pub fn new(config_dir: &Path) -> Self {
        Self {
            path: config_dir.join(CONFIG_FILE),
        }
    }

    pub fn load(&self) -> ModelConfig {
        self.read_file().unwrap_or_default()
    }

    pub fn mark_api_key_present(&self, present: bool) -> AppResult<()> {
        let mut config = self.load();
        if config.has_api_key == present {
            return Ok(());
        }
        config.has_api_key = present;
        self.write_file(&config)
    }

    fn read_file(&self) -> Option<ModelConfig> {
        std::fs::read_to_string(&self.path)
            .ok()
            .and_then(|raw| serde_json::from_str::<ModelConfig>(&raw).ok())
    }

    fn write_file(&self, config: &ModelConfig) -> AppResult<()> {
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(&self.path, serde_json::to_string_pretty(config)?)?;
        Ok(())
    }

    pub fn save(&self, input: &ModelConfigInput) -> AppResult<ModelConfig> {
        if input.base_url.trim().is_empty() {
            return Err(AppError::Message("Base URL 不能为空".into()));
        }
        if input.model.trim().is_empty() {
            return Err(AppError::Message("模型名不能为空".into()));
        }
        let mut has_api_key = self.load().has_api_key;
        if let Some(key) = input.api_key.as_deref() {
            let key = key.trim();
            if !key.is_empty() {
                save_api_key(key)?;
                has_api_key = true;
            }
        }
        let config = ModelConfig {
            base_url: input.base_url.trim().trim_end_matches('/').to_string(),
            model: input.model.trim().to_string(),
            temperature: input.temperature.clamp(0.0, 2.0),
            max_tokens: input.max_tokens.clamp(64, 200_000),
            embedding_mode: if ["off", "local", "api"].contains(&input.embedding_mode.as_str()) {
                input.embedding_mode.clone()
            } else {
                "off".into()
            },
            embedding_model: input
                .embedding_model
                .clone()
                .filter(|v| !v.trim().is_empty()),
            embedding_base_url: input
                .embedding_base_url
                .clone()
                .map(|value| value.trim().trim_end_matches('/').to_string())
                .filter(|value| !value.is_empty()),
            embedding_dimensions: input.embedding_dimensions.filter(|value| *value > 0),
            embedding_batch_size: input.embedding_batch_size.clamp(1, 256),
            embedding_auto_index: input.embedding_auto_index,
            has_api_key,
        };
        self.write_file(&config)?;
        Ok(config)
    }
}

pub fn save_api_key(key: &str) -> AppResult<()> {
    save_api_key_for(TEXT_KEY_ACCOUNT, key)
}

pub(crate) fn keyring_failure(operation: &str, error: keyring::Error) -> AppError {
    let guidance = match error {
        keyring::Error::NoStorageAccess(_) => "系统钥匙串已锁定或当前会话没有访问权限，请在桌面钥匙串中完成初始化或解锁后重试。",
        #[cfg(target_os = "linux")]
        keyring::Error::PlatformFailure(_) => "当前 Linux 会话无法访问 Secret Service（org.freedesktop.secrets）。请安装并启动 GNOME Keyring 等系统钥匙串服务，并与应用使用同一桌面登录会话。Ubuntu/Debian：sudo apt install gnome-keyring libsecret-tools，安装后重新登录。",
        keyring::Error::NoEntry => "未找到已保存的密钥，请在模型与 API 中重新保存。",
        _ => "系统安全存储无法完成操作，请检查系统钥匙串的状态和应用访问权限后重试。",
    };
    AppError::Message(format!("{operation}系统钥匙串失败：{guidance}"))
}

fn save_api_key_for(account: &str, key: &str) -> AppResult<()> {
    let entry = keyring::Entry::new(KEYRING_SERVICE, account)
        .map_err(|error| keyring_failure("访问", error))?;
    entry
        .set_password(key)
        .map_err(|error| keyring_failure("写入", error))
}

fn load_api_key_for(account: &str) -> AppResult<Option<String>> {
    let entry = keyring::Entry::new(KEYRING_SERVICE, account)
        .map_err(|error| keyring_failure("访问", error))?;
    match entry.get_password() {
        Ok(key) => Ok(Some(key)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(error) => Err(keyring_failure("读取", error)),
    }
}

pub fn chat_completions_url(base_url: &str) -> String {
    let base = base_url.trim().trim_end_matches('/');
    if base.ends_with("/chat/completions") {
        base.to_string()
    } else {
        format!("{base}/chat/completions")
    }
}

pub async fn test_connection(config: &ModelConfig, key: Option<&str>) -> ModelTestResult {
    let started = Instant::now();
    let key = match key {
        Some(key) => key,
        None => {
            return ModelTestResult {
                ok: false,
                message: "尚未保存 API Key".into(),
                latency_ms: started.elapsed().as_millis() as u32,
                model: config.model.clone(),
            }
        }
    };
    let client = match reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .build()
    {
        Ok(client) => client,
        Err(e) => {
            return ModelTestResult {
                ok: false,
                message: format!("初始化网络客户端失败：{e}"),
                latency_ms: started.elapsed().as_millis() as u32,
                model: config.model.clone(),
            }
        }
    };
    let response = client
        .post(chat_completions_url(&config.base_url))
        .bearer_auth(key)
        .json(&json!({
            "model": config.model,
            "messages": [
                {"role": "system", "content": "Reply with the single word: ok"},
                {"role": "user", "content": "ping"}
            ],
            "max_tokens": 8,
            "stream": false
        }))
        .send()
        .await;
    let latency_ms = started.elapsed().as_millis() as u32;
    match response {
        Ok(resp) if resp.status().is_success() => ModelTestResult {
            ok: true,
            message: "连接成功".into(),
            latency_ms,
            model: config.model.clone(),
        },
        Ok(resp) => {
            let status = resp.status();
            let body = resp.text().await.unwrap_or_default();
            let detail: String = body.chars().take(300).collect();
            ModelTestResult {
                ok: false,
                message: format!("服务返回 {status}：{detail}"),
                latency_ms,
                model: config.model.clone(),
            }
        }
        Err(e) => ModelTestResult {
            ok: false,
            message: format!("连接失败：{e}"),
            latency_ms,
            model: config.model.clone(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_normalization() {
        assert_eq!(
            chat_completions_url("https://api.openai.com/v1/"),
            "https://api.openai.com/v1/chat/completions"
        );
        assert_eq!(
            chat_completions_url("http://localhost:8080/v1/chat/completions"),
            "http://localhost:8080/v1/chat/completions"
        );
    }

    #[test]
    fn config_file_never_contains_api_key() {
        let dir = tempfile::tempdir().unwrap();
        let store = ModelStore::new(dir.path());
        let config = ModelConfig {
            base_url: "http://localhost:1234/v1".into(),
            model: "local".into(),
            temperature: 0.7,
            max_tokens: 512,
            embedding_mode: "off".into(),
            embedding_model: None,
            embedding_base_url: None,
            embedding_dimensions: None,
            embedding_batch_size: 32,
            embedding_auto_index: false,
            has_api_key: true,
        };
        store.write_file(&config).unwrap();
        let loaded = store.load();
        assert_eq!(loaded.model, "local");
        assert!(loaded.has_api_key);
        let raw = std::fs::read_to_string(dir.path().join(CONFIG_FILE)).unwrap();
        assert!(!raw.contains("sk-"));
        assert!(!raw.contains("api_key"));
    }

    #[test]
    fn saving_model_settings_without_new_key_preserves_presence() {
        let dir = tempfile::tempdir().unwrap();
        let store = ModelStore::new(dir.path());
        let existing = ModelConfig {
            base_url: "http://localhost:1234/v1".into(),
            model: "local".into(),
            temperature: 0.7,
            max_tokens: 512,
            embedding_mode: "off".into(),
            embedding_model: None,
            embedding_base_url: None,
            embedding_dimensions: None,
            embedding_batch_size: 32,
            embedding_auto_index: false,
            has_api_key: true,
        };
        store.write_file(&existing).unwrap();

        let saved = store
            .save(&ModelConfigInput {
                base_url: "http://localhost:5678/v1".into(),
                model: "updated".into(),
                temperature: 0.5,
                max_tokens: 1024,
                embedding_mode: "api".into(),
                embedding_model: Some("text-embedding-3-small".into()),
                embedding_base_url: Some("https://embed.example/v1".into()),
                embedding_dimensions: Some(1536),
                embedding_batch_size: 48,
                embedding_auto_index: true,
                api_key: None,
            })
            .unwrap();

        assert!(saved.has_api_key);
        assert!(store.load().has_api_key);
        let loaded = store.load();
        assert_eq!(loaded.embedding_mode, "api");
        assert_eq!(
            loaded.embedding_model.as_deref(),
            Some("text-embedding-3-small")
        );
        assert_eq!(loaded.embedding_dimensions, Some(1536));
        assert_eq!(loaded.embedding_batch_size, 48);
        assert!(loaded.embedding_auto_index);
        let raw = std::fs::read_to_string(dir.path().join(CONFIG_FILE)).unwrap();
        assert!(!raw.contains("api_key"));
    }

    #[test]
    fn service_credentials_have_independent_accounts_and_caches() {
        assert_ne!(TEXT_KEY_ACCOUNT, IMAGE_KEY_ACCOUNT);
        assert_ne!(TEXT_KEY_ACCOUNT, EMBEDDING_KEY_ACCOUNT);
        assert_ne!(IMAGE_KEY_ACCOUNT, EMBEDDING_KEY_ACCOUNT);
        let text = ApiKeyCache::default();
        let embedding = ApiKeyCache::for_account(EMBEDDING_KEY_ACCOUNT);
        text.set("text-fixture-key".into()).unwrap();
        embedding.set("embedding-fixture-key".into()).unwrap();
        assert_eq!(text.get().unwrap().as_deref(), Some("text-fixture-key"));
        assert_eq!(
            embedding.get().unwrap().as_deref(),
            Some("embedding-fixture-key")
        );
        let dir = tempfile::tempdir().unwrap();
        let store = ModelStore::new(dir.path());
        assert!(store.embedding_credentials().unwrap().use_text_key);
        store.save_embedding_credentials(false, None).unwrap();
        let reopened = ModelStore::new(dir.path());
        assert!(!reopened.embedding_credentials().unwrap().use_text_key);
        let raw = std::fs::read_to_string(dir.path().join("embedding-key.json")).unwrap();
        assert!(!raw.contains("fixture-key"));
        assert!(!raw.contains("\"apiKey\""));
        std::fs::write(dir.path().join("embedding-key.json"), "{broken").unwrap();
        assert!(reopened.embedding_credentials().is_err());
        reopened.save_embedding_credentials(false, None).unwrap();
        assert!(!reopened.embedding_credentials().unwrap().use_text_key);
    }

    #[test]
    fn keyring_errors_give_recovery_steps_without_echoing_platform_details() {
        let error = keyring::Error::PlatformFailure(Box::new(std::io::Error::other(
            "org.freedesktop.secrets missing; private-test-marker",
        )));
        let message = keyring_failure("写入", error).to_string();
        assert!(message.contains("写入系统钥匙串失败"));
        assert!(!message.contains("private-test-marker"));
        #[cfg(target_os = "linux")]
        {
            assert!(message.contains("Secret Service"));
            assert!(message.contains("gnome-keyring"));
        }
        let locked = keyring_failure(
            "读取",
            keyring::Error::NoStorageAccess(Box::new(std::io::Error::from(
                std::io::ErrorKind::PermissionDenied,
            ))),
        )
        .to_string();
        assert!(locked.contains("解锁"));
    }

    #[test]
    #[ignore = "requires an available and unlocked system keyring"]
    fn system_keyring_roundtrip() {
        let account = format!("verification-{}", uuid::Uuid::new_v4());
        let entry = keyring::Entry::new("com.canonweave.keyring-verification", &account).unwrap();
        entry
            .set_password("public-disposable-verification-value")
            .expect("system keyring write failed");
        let read = entry.get_password();
        let cleanup = entry.delete_credential();
        assert!(
            matches!(read,Ok(value) if value=="public-disposable-verification-value"),
            "system keyring readback failed"
        );
        assert!(
            cleanup.is_ok(),
            "system keyring verification item cleanup failed"
        );
        assert!(matches!(entry.get_password(), Err(keyring::Error::NoEntry)));
    }
}

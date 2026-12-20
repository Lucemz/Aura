use std::collections::BTreeMap;
use std::fs;
use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::{Local, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use tauri::{AppHandle, Runtime};
use tokio::sync::Mutex;

use crate::core::config;
use crate::services::ytm;

#[derive(Default)]
pub struct AISearchState {
    pub inner: Mutex<AISearchInner>,
}

#[derive(Default)]
pub struct AISearchInner {
    pub cached_models_key: Option<String>,
    pub cached_models: Vec<DynamicModelInfo>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DynamicModelInfo {
    pub id: String,
    #[serde(rename = "displayName")]
    pub display_name: String,
    pub provider: String,
    #[serde(rename = "inputTokenLimit")]
    pub input_token_limit: u64,
    #[serde(rename = "outputTokenLimit")]
    pub output_token_limit: u64,
    #[serde(rename = "supportsThinking")]
    pub supports_thinking: bool,
}

#[derive(Clone, Debug, Default)]
pub struct ApiCallTelemetry {
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    pub reasoning_tokens: u64,
    pub total_tokens: u64,
    pub latency_ms: u64,
    pub service_tier: String,
    pub model_version: String,
    pub rate_limit_remaining_requests: Option<u64>,
    pub rate_limit_limit_requests: Option<u64>,
    pub rate_limit_remaining_tokens: Option<u64>,
    pub rate_limit_limit_tokens: Option<u64>,
    pub rate_limit_reset: String,
}

#[derive(Clone, Debug)]
pub struct SongSuggestion {
    pub title: String,
    pub artist: String,
    pub reason: String,
}

fn system_instruction() -> String {
    let lang = if config::is_spanish_system() {
        "Spanish"
    } else {
        "English"
    };
    format!(
        "Return ONLY a valid JSON array of 8 real songs matching the user's mood, activity, or genre request. Write 'reason' in the same language as the user's prompt (default {lang}, max 10 words). No markdown:\n[{{\"title\":\"Song Title\",\"artist\":\"Artist Name\",\"reason\":\"Short reason\"}}]"
    )
}

fn today_key() -> String {
    Local::now().format("%Y-%m-%d").to_string()
}

pub fn detect_provider(api_key: &str) -> &'static str {
    let trimmed = api_key.trim();
    if trimmed.is_empty() || trimmed.starts_with("pk_") || trimmed.starts_with("sk_") {
        return "pollinations";
    }
    if trimmed.starts_with("AIza") || trimmed.starts_with("AQ.") {
        return "gemini";
    }
    if trimmed.starts_with("gsk_") {
        return "groq";
    }
    if trimmed.starts_with("sk-or-") {
        return "openrouter";
    }
    if trimmed.starts_with("sk-ant-") {
        return "anthropic";
    }
    if trimmed.starts_with("sk-") {
        return "openai";
    }
    "gemini"
}

pub fn mask_api_key(key: &str) -> String {
    let trimmed = key.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let char_count = trimmed.chars().count();
    if char_count <= 8 {
        return "••••••••".to_string();
    }
    let suffix: String = trimmed.chars().rev().take(4).collect::<Vec<_>>().into_iter().rev().collect();
    format!("••••••••{suffix}")
}

pub fn prune_old_telemetry(mut settings: Map<String, Value>) -> Map<String, Value> {
    if let Some(Value::Object(daily)) = settings.get("dailyUsage").cloned() {
        if daily.len() > 7 {
            let mut sorted_dates: Vec<String> = daily.keys().cloned().collect();
            sorted_dates.sort_by(|a, b| b.cmp(a));
            let mut trimmed = Map::new();
            for date_key in sorted_dates.into_iter().take(7) {
                if let Some(val) = daily.get(&date_key) {
                    trimmed.insert(date_key, val.clone());
                }
            }
            settings.insert("dailyUsage".to_string(), Value::Object(trimmed));
        }
    }
    settings
}

fn load_raw_settings() -> Map<String, Value> {
    let Ok(bytes) = fs::read(config::settings_file()) else {
        return Map::new();
    };
    let Ok(Value::Object(map)) = serde_json::from_slice::<Value>(&bytes) else {
        return Map::new();
    };
    prune_old_telemetry(map)
}

fn save_raw_settings(settings: Map<String, Value>) {
    let pruned = prune_old_telemetry(settings);
    if let Ok(bytes) = serde_json::to_vec_pretty(&Value::Object(pruned)) {
        config::write_secure_file(&config::settings_file(), &bytes);
    }
}

pub fn get_api_key() -> String {
    let settings = load_raw_settings();
    settings
        .get("apiKey")
        .or_else(|| settings.get("geminiApiKey"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string()
}

pub async fn set_api_key(state: &Arc<AISearchState>, key: &str) -> bool {
    let trimmed = key.trim().to_string();
    let mut current = load_raw_settings();
    current.insert("apiKey".to_string(), Value::String(trimmed.clone()));
    current.insert("geminiApiKey".to_string(), Value::String(trimmed));
    {
        let mut guard = state.inner.lock().await;
        guard.cached_models_key = None;
    }
    save_raw_settings(current);
    true
}

fn default_fallback_model(provider: &str) -> DynamicModelInfo {
    match provider {
        "gemini" => DynamicModelInfo {
            id: "gemini-2.5-flash".to_string(),
            display_name: "Gemini 2.5 Flash".to_string(),
            provider: "gemini".to_string(),
            input_token_limit: 1_048_576,
            output_token_limit: 65_536,
            supports_thinking: true,
        },
        "openai" => DynamicModelInfo {
            id: "gpt-4o-mini".to_string(),
            display_name: "GPT-4o mini".to_string(),
            provider: "openai".to_string(),
            input_token_limit: 128_000,
            output_token_limit: 16_384,
            supports_thinking: false,
        },
        "groq" => DynamicModelInfo {
            id: "llama-3.3-70b-versatile".to_string(),
            display_name: "Llama 3.3 70B Versatile".to_string(),
            provider: "groq".to_string(),
            input_token_limit: 128_000,
            output_token_limit: 32_768,
            supports_thinking: false,
        },
        "anthropic" => DynamicModelInfo {
            id: "claude-sonnet-4-20250514".to_string(),
            display_name: "Claude Sonnet 4".to_string(),
            provider: "anthropic".to_string(),
            input_token_limit: 200_000,
            output_token_limit: 8_192,
            supports_thinking: true,
        },
        "openrouter" => DynamicModelInfo {
            id: "openai/gpt-4o-mini".to_string(),
            display_name: "OpenAI: GPT-4o mini".to_string(),
            provider: "openrouter".to_string(),
            input_token_limit: 128_000,
            output_token_limit: 16_384,
            supports_thinking: false,
        },
        _ => DynamicModelInfo {
            id: "openai-fast".to_string(),
            display_name: "GPT-OSS 20B (Free Keyless)".to_string(),
            provider: "pollinations".to_string(),
            input_token_limit: 32_768,
            output_token_limit: 4_096,
            supports_thinking: true,
        },
    }
}

pub async fn fetch_available_models(
    client: &reqwest::Client,
    state: &Arc<AISearchState>,
    api_key: &str,
    force_refresh: bool,
) -> Vec<DynamicModelInfo> {
    let trimmed = api_key.trim().to_string();
    if !force_refresh {
        let guard = state.inner.lock().await;
        if guard.cached_models_key.as_deref() == Some(trimmed.as_str())
            && !guard.cached_models.is_empty()
        {
            return guard.cached_models.clone();
        }
    }

    let provider = detect_provider(&trimmed);
    let discovered = match provider {
        "gemini" => fetch_gemini_models(client, &trimmed).await,
        "groq" => {
            fetch_openai_compatible_models(
                client,
                "https://api.groq.com/openai/v1/models",
                &trimmed,
                "groq",
            )
            .await
        }
        "openrouter" => fetch_openrouter_models(client, &trimmed).await,
        "anthropic" => fetch_anthropic_models(client, &trimmed).await,
        "openai" => {
            fetch_openai_compatible_models(
                client,
                "https://api.openai.com/v1/models",
                &trimmed,
                "openai",
            )
            .await
        }
        _ => fetch_pollinations_models(client, &trimmed).await,
    };

    if discovered.is_empty() {
        return vec![default_fallback_model(provider)];
    }

    let mut guard = state.inner.lock().await;
    guard.cached_models_key = Some(trimmed);
    guard.cached_models = discovered.clone();
    discovered
}

async fn fetch_gemini_models(client: &reqwest::Client, api_key: &str) -> Vec<DynamicModelInfo> {
    let Ok(resp) = client
        .get("https://generativelanguage.googleapis.com/v1beta/models?pageSize=200")
        .header("x-goog-api-key", api_key)
        .timeout(Duration::from_secs(10))
        .send()
        .await
    else {
        return Vec::new();
    };

    if !resp.status().is_success() {
        return Vec::new();
    }
    let Ok(root) = resp.json::<Value>().await else {
        return Vec::new();
    };
    let Some(models) = root.get("models").and_then(|v| v.as_array()) else {
        return Vec::new();
    };

    let excluded = [
        "tts",
        "image",
        "nano-banana",
        "robotics",
        "computer-use",
        "transcribe",
        "lyria",
        "embedding",
        "aqa",
        "imagen",
        "veo",
        "learnlm",
    ];

    let mut results = Vec::new();
    for item in models {
        let Some(raw_name) = item.get("name").and_then(|v| v.as_str()) else {
            continue;
        };
        let Some(methods) = item
            .get("supportedGenerationMethods")
            .and_then(|v| v.as_array())
        else {
            continue;
        };
        if !methods
            .iter()
            .any(|m| m.as_str() == Some("generateContent"))
        {
            continue;
        }
        let id = raw_name.replace("models/", "");
        let lower_id = id.to_lowercase();
        if excluded.iter().any(|s| lower_id.contains(s)) {
            continue;
        }

        results.push(DynamicModelInfo {
            display_name: item
                .get("displayName")
                .and_then(|v| v.as_str())
                .unwrap_or(&id)
                .to_string(),
            id,
            provider: "gemini".to_string(),
            input_token_limit: item
                .get("inputTokenLimit")
                .and_then(|v| v.as_u64())
                .unwrap_or(1_048_576),
            output_token_limit: item
                .get("outputTokenLimit")
                .and_then(|v| v.as_u64())
                .unwrap_or(65_536),
            supports_thinking: item
                .get("thinking")
                .and_then(|v| v.as_bool())
                .unwrap_or(false),
        });
    }

    let priority_order = [
        "gemini-3.8-flash",
        "gemini-flash-latest",
        "gemini-pro-latest",
        "gemini-3.7-flash",
        "gemini-3.6-flash",
        "gemini-3.5-flash",
        "gemini-3.5-flash-lite",
        "gemini-3.1-pro-preview",
        "gemini-3.1-flash-lite",
        "gemini-3-flash-preview",
        "gemini-2.5-flash",
        "gemini-2.5-pro",
        "gemini-4-argon",
        "gemma-4-31b-it",
        "gemma-4-26b-a4b-it",
    ];

    results.sort_by(|a, b| {
        let idx_a = priority_order
            .iter()
            .position(|&p| p == a.id)
            .unwrap_or(999);
        let idx_b = priority_order
            .iter()
            .position(|&p| p == b.id)
            .unwrap_or(999);
        idx_a
            .cmp(&idx_b)
            .then_with(|| a.display_name.cmp(&b.display_name))
    });

    results
}

async fn fetch_openai_compatible_models(
    client: &reqwest::Client,
    endpoint: &str,
    api_key: &str,
    provider: &str,
) -> Vec<DynamicModelInfo> {
    let Ok(resp) = client
        .get(endpoint)
        .bearer_auth(api_key)
        .timeout(Duration::from_secs(10))
        .send()
        .await
    else {
        return Vec::new();
    };
    if !resp.status().is_success() {
        return Vec::new();
    }
    let Ok(root) = resp.json::<Value>().await else {
        return Vec::new();
    };
    let Some(list) = root.get("data").and_then(|v| v.as_array()) else {
        return Vec::new();
    };

    let excluded = [
        "whisper",
        "tts",
        "dall-e",
        "embedding",
        "moderation",
        "audio",
        "realtime",
        "transcribe",
        "guard",
        "vision-preview",
    ];
    let allowed_openai = ["gpt-4", "gpt-5", "o1", "o3", "o4", "chatgpt"];

    let mut results = Vec::new();
    for item in list {
        let Some(id) = item.get("id").and_then(|v| v.as_str()) else {
            continue;
        };
        let lower = id.to_lowercase();
        if excluded.iter().any(|s| lower.contains(s)) {
            continue;
        }
        if provider == "openai" && !allowed_openai.iter().any(|p| lower.starts_with(p)) {
            continue;
        }
        let ctx = item
            .get("context_window")
            .and_then(|v| v.as_u64())
            .unwrap_or(128_000);
        let max_out = item
            .get("max_completion_tokens")
            .and_then(|v| v.as_u64())
            .unwrap_or(16_384);
        results.push(DynamicModelInfo {
            id: id.to_string(),
            display_name: id.to_string(),
            provider: provider.to_string(),
            input_token_limit: ctx,
            output_token_limit: max_out,
            supports_thinking: lower.starts_with("o1")
                || lower.starts_with("o3")
                || lower.starts_with("o4")
                || lower.contains("deepseek")
                || lower.contains("qwen"),
        });
    }

    results.sort_by(|a, b| a.id.cmp(&b.id));
    results
}

async fn fetch_openrouter_models(client: &reqwest::Client, api_key: &str) -> Vec<DynamicModelInfo> {
    let Ok(resp) = client
        .get("https://openrouter.ai/api/v1/models")
        .bearer_auth(api_key)
        .timeout(Duration::from_secs(10))
        .send()
        .await
    else {
        return Vec::new();
    };
    if !resp.status().is_success() {
        return Vec::new();
    }
    let Ok(root) = resp.json::<Value>().await else {
        return Vec::new();
    };
    let Some(list) = root.get("data").and_then(|v| v.as_array()) else {
        return Vec::new();
    };

    let popular = [
        "anthropic/",
        "google/",
        "openai/",
        "meta-llama/",
        "deepseek/",
    ];
    let mut candidates = Vec::new();
    for item in list {
        let Some(id) = item.get("id").and_then(|v| v.as_str()) else {
            continue;
        };
        let name = item
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or(id)
            .to_string();
        let ctx = item
            .get("context_length")
            .and_then(|v| v.as_u64())
            .unwrap_or(128_000);
        let max_out = item
            .pointer("/top_provider/max_completion_tokens")
            .and_then(|v| v.as_u64())
            .unwrap_or(8_192);
        candidates.push(DynamicModelInfo {
            id: id.to_string(),
            display_name: name,
            provider: "openrouter".to_string(),
            input_token_limit: ctx,
            output_token_limit: max_out,
            supports_thinking: false,
        });
    }

    candidates.sort_by(|a, b| {
        let idx_a = popular
            .iter()
            .position(|p| a.id.starts_with(p))
            .unwrap_or(usize::MAX);
        let idx_b = popular
            .iter()
            .position(|p| b.id.starts_with(p))
            .unwrap_or(usize::MAX);
        idx_a
            .cmp(&idx_b)
            .then_with(|| a.display_name.cmp(&b.display_name))
            .then_with(|| a.id.cmp(&b.id))
    });
    candidates.truncate(120);
    candidates
}

async fn fetch_anthropic_models(client: &reqwest::Client, api_key: &str) -> Vec<DynamicModelInfo> {
    let Ok(resp) = client
        .get("https://api.anthropic.com/v1/models")
        .header("x-api-key", api_key)
        .header("anthropic-version", "2023-06-01")
        .timeout(Duration::from_secs(10))
        .send()
        .await
    else {
        return Vec::new();
    };
    if !resp.status().is_success() {
        return Vec::new();
    }
    let Ok(root) = resp.json::<Value>().await else {
        return Vec::new();
    };
    let Some(list) = root.get("data").and_then(|v| v.as_array()) else {
        return Vec::new();
    };

    let mut results = Vec::new();
    for item in list {
        let Some(id) = item.get("id").and_then(|v| v.as_str()) else {
            continue;
        };
        let name = item
            .get("display_name")
            .and_then(|v| v.as_str())
            .unwrap_or(id)
            .to_string();
        results.push(DynamicModelInfo {
            id: id.to_string(),
            display_name: name,
            provider: "anthropic".to_string(),
            input_token_limit: 200_000,
            output_token_limit: 8_192,
            supports_thinking: id.contains("sonnet") || id.contains("opus"),
        });
    }
    results
}

async fn fetch_pollinations_models(client: &reqwest::Client, api_key: &str) -> Vec<DynamicModelInfo> {
    let endpoints = if !api_key.is_empty() {
        [
            "https://gen.pollinations.ai/text/models",
            "https://text.pollinations.ai/models",
        ]
    } else {
        [
            "https://text.pollinations.ai/models",
            "https://gen.pollinations.ai/text/models",
        ]
    };

    for endpoint in endpoints {
        let mut req = client.get(endpoint).timeout(Duration::from_secs(6));
        if !api_key.is_empty() {
            req = req.bearer_auth(api_key);
        }
        let Ok(resp) = req.send().await else {
            continue;
        };
        if !resp.status().is_success() {
            continue;
        }
        let Ok(list) = resp.json::<Vec<Value>>().await else {
            continue;
        };

        let mut results = Vec::new();
        for item in list {
            let Some(name) = item.get("name").and_then(|v| v.as_str()) else {
                continue;
            };
            let desc = item
                .get("description")
                .and_then(|v| v.as_str())
                .unwrap_or(name);
            let reasoning = item
                .get("reasoning")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            results.push(DynamicModelInfo {
                id: name.to_string(),
                display_name: format!("{desc} [{name}]"),
                provider: "pollinations".to_string(),
                input_token_limit: 32_768,
                output_token_limit: 4_096,
                supports_thinking: reasoning,
            });
        }
        if !results.is_empty() {
            return results;
        }
    }

    Vec::new()
}

async fn fetch_openrouter_key_info(client: &reqwest::Client, api_key: &str) -> Option<Value> {
    let resp = client
        .get("https://openrouter.ai/api/v1/key")
        .bearer_auth(api_key)
        .timeout(Duration::from_secs(8))
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let root: Value = resp.json().await.ok()?;
    root.get("data").cloned()
}

pub async fn save_ai_config(
    client: &reqwest::Client,
    state: &Arc<AISearchState>,
    model: &str,
    api_key: &str,
) -> Value {
    let trimmed_key = api_key.trim();
    let mut current = load_raw_settings();
    let previous_key = current
        .get("apiKey")
        .or_else(|| current.get("geminiApiKey"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();

    let masked_prev = mask_api_key(&previous_key);
    let effective_key = if trimmed_key == masked_prev {
        previous_key.clone()
    } else if !masked_prev.is_empty() && trimmed_key.starts_with(&masked_prev) {
        trimmed_key[masked_prev.len()..].trim().to_string()
    } else {
        trimmed_key.replace('•', "").trim().to_string()
    };

    current.insert("apiKey".to_string(), Value::String(effective_key.clone()));
    current.insert(
        "geminiApiKey".to_string(),
        Value::String(effective_key.clone()),
    );

    let key_changed = previous_key != effective_key;
    let models = fetch_available_models(client, state, &effective_key, key_changed).await;

    let mut chosen_model = model.to_string();
    if key_changed || !models.iter().any(|m| m.id == chosen_model) {
        chosen_model = models
            .first()
            .map(|m| m.id.clone())
            .unwrap_or_else(|| default_fallback_model(detect_provider(&effective_key)).id);
    }

    current.insert("selectedModel".to_string(), Value::String(chosen_model));
    save_raw_settings(current);
    get_ai_status(client, state).await
}

pub async fn get_ai_status(client: &reqwest::Client, state: &Arc<AISearchState>) -> Value {
    let mut settings = load_raw_settings();
    let api_key = settings
        .get("apiKey")
        .or_else(|| settings.get("geminiApiKey"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let provider = detect_provider(&api_key);

    let models = fetch_available_models(client, state, &api_key, false).await;
    let mut selected_model = settings
        .get("selectedModel")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    if !models.iter().any(|m| m.id == selected_model) {
        selected_model = models
            .first()
            .map(|m| m.id.clone())
            .unwrap_or_else(|| default_fallback_model(provider).id);
        settings.insert(
            "selectedModel".to_string(),
            Value::String(selected_model.clone()),
        );
        save_raw_settings(settings.clone());
    }

    let active_model_info = models
        .iter()
        .find(|m| m.id == selected_model)
        .cloned()
        .unwrap_or_else(|| DynamicModelInfo {
            id: selected_model.clone(),
            display_name: selected_model.clone(),
            provider: provider.to_string(),
            input_token_limit: 128_000,
            output_token_limit: 8_192,
            supports_thinking: false,
        });

    let today = today_key();
    let daily = settings
        .get("dailyUsage")
        .and_then(|v| v.as_object())
        .cloned()
        .unwrap_or_default();

    let model_usage = daily
        .get(&today)
        .and_then(|d| d.get("byModel"))
        .and_then(|bm| bm.get(&active_model_info.id))
        .and_then(|m| m.as_object());

    let requests_today = model_usage
        .and_then(|m| m.get("requests"))
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let tokens_today = model_usage
        .and_then(|m| m.get("tokens"))
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let prompt_tokens_today = model_usage
        .and_then(|m| m.get("promptTokens"))
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let completion_tokens_today = model_usage
        .and_then(|m| m.get("completionTokens"))
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let reasoning_tokens_today = model_usage
        .and_then(|m| m.get("reasoningTokens"))
        .and_then(|v| v.as_u64())
        .unwrap_or(0);

    let last_telemetry = settings
        .get("lastApiTelemetry")
        .cloned()
        .unwrap_or_else(|| json!({}));

    let mut tokens_7d: u64 = 0;
    let mut requests_7d: u64 = 0;
    for day_info in daily.values() {
        if let Some(day_model) = day_info
            .get("byModel")
            .and_then(|bm| bm.get(&active_model_info.id))
        {
            tokens_7d += day_model.get("tokens").and_then(|v| v.as_u64()).unwrap_or(0);
            requests_7d += day_model
                .get("requests")
                .and_then(|v| v.as_u64())
                .unwrap_or(0);
        }
    }

    let open_router_credits = if provider == "openrouter" && !api_key.is_empty() {
        fetch_openrouter_key_info(client, &api_key)
            .await
            .unwrap_or_else(|| json!({}))
    } else {
        json!({})
    };

    json!({
        "selectedModel": active_model_info.id,
        "activeModel": active_model_info.id,
        "activeModelName": active_model_info.display_name,
        "provider": provider,
        "hasApiKey": !api_key.is_empty(),
        "apiKey": mask_api_key(&api_key),
        "usingApiKey": !api_key.is_empty(),
        "inputTokenLimit": active_model_info.input_token_limit,
        "outputTokenLimit": active_model_info.output_token_limit,
        "supportsThinking": active_model_info.supports_thinking,
        "availableModels": models,
        "requestsToday": requests_today,
        "tokensToday": tokens_today,
        "promptTokensToday": prompt_tokens_today,
        "completionTokensToday": completion_tokens_today,
        "reasoningTokensToday": reasoning_tokens_today,
        "tokensLast7Days": tokens_7d,
        "requestsLast7Days": requests_7d,
        "trackedDaysCount": daily.len(),
        "lastTelemetry": last_telemetry,
        "openRouterKeyInfo": open_router_credits
    })
}

fn record_telemetry(model_id: &str, provider: &str, tel: &ApiCallTelemetry) {
    let mut settings = load_raw_settings();
    let today = today_key();
    let mut daily = settings
        .get("dailyUsage")
        .and_then(|v| v.as_object())
        .cloned()
        .unwrap_or_default();

    let mut today_entry = daily
        .get(&today)
        .and_then(|v| v.as_object())
        .cloned()
        .unwrap_or_default();

    let prev_req = today_entry
        .get("requests")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let prev_tok = today_entry
        .get("tokens")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    today_entry.insert("requests".to_string(), json!(prev_req + 1));
    today_entry.insert("tokens".to_string(), json!(prev_tok + tel.total_tokens));
    today_entry.insert("lastTokens".to_string(), json!(tel.total_tokens));

    let mut by_model = today_entry
        .get("byModel")
        .and_then(|v| v.as_object())
        .cloned()
        .unwrap_or_default();
    let mut model_entry = by_model
        .get(model_id)
        .and_then(|v| v.as_object())
        .cloned()
        .unwrap_or_default();

    let m_req = model_entry
        .get("requests")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let m_tok = model_entry
        .get("tokens")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let m_prompt = model_entry
        .get("promptTokens")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let m_comp = model_entry
        .get("completionTokens")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let m_reason = model_entry
        .get("reasoningTokens")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);

    model_entry.insert("requests".to_string(), json!(m_req + 1));
    model_entry.insert("tokens".to_string(), json!(m_tok + tel.total_tokens));
    model_entry.insert("promptTokens".to_string(), json!(m_prompt + tel.prompt_tokens));
    model_entry.insert(
        "completionTokens".to_string(),
        json!(m_comp + tel.completion_tokens),
    );
    model_entry.insert(
        "reasoningTokens".to_string(),
        json!(m_reason + tel.reasoning_tokens),
    );

    by_model.insert(model_id.to_string(), Value::Object(model_entry));
    today_entry.insert("byModel".to_string(), Value::Object(by_model));
    daily.insert(today, Value::Object(today_entry));
    settings.insert("dailyUsage".to_string(), Value::Object(daily));

    let mut last_dict = BTreeMap::<String, Value>::new();
    last_dict.insert("modelId".to_string(), json!(model_id));
    last_dict.insert("provider".to_string(), json!(provider));
    last_dict.insert("promptTokens".to_string(), json!(tel.prompt_tokens));
    last_dict.insert("completionTokens".to_string(), json!(tel.completion_tokens));
    last_dict.insert("reasoningTokens".to_string(), json!(tel.reasoning_tokens));
    last_dict.insert("totalTokens".to_string(), json!(tel.total_tokens));
    last_dict.insert("latencyMs".to_string(), json!(tel.latency_ms));
    last_dict.insert("serviceTier".to_string(), json!(tel.service_tier));
    last_dict.insert("modelVersion".to_string(), json!(tel.model_version));
    last_dict.insert("rateLimitReset".to_string(), json!(tel.rate_limit_reset));
    last_dict.insert("timestamp".to_string(), json!(Utc::now().to_rfc3339()));

    if let Some(v) = tel.rate_limit_remaining_requests {
        last_dict.insert("rateLimitRemainingRequests".to_string(), json!(v));
    }
    if let Some(v) = tel.rate_limit_limit_requests {
        last_dict.insert("rateLimitLimitRequests".to_string(), json!(v));
    }
    if let Some(v) = tel.rate_limit_remaining_tokens {
        last_dict.insert("rateLimitRemainingTokens".to_string(), json!(v));
    }
    if let Some(v) = tel.rate_limit_limit_tokens {
        last_dict.insert("rateLimitLimitTokens".to_string(), json!(v));
    }

    settings.insert(
        "lastApiTelemetry".to_string(),
        serde_json::to_value(last_dict).unwrap_or_else(|_| json!({})),
    );
    save_raw_settings(settings);
}

pub async fn recommend_songs<R: Runtime>(
    app: &AppHandle<R>,
    client: &reqwest::Client,
    state: &Arc<AISearchState>,
    prompt: &str,
) -> Value {
    let clean_prompt = prompt.trim();
    if clean_prompt.is_empty() {
        return json!({ "ok": false, "error": "Empty prompt.", "songs": [] });
    }

    let status = get_ai_status(client, state).await;
    let active_model_id = status
        .get("activeModel")
        .and_then(|v| v.as_str())
        .unwrap_or("openai-fast")
        .to_string();
    let provider = status
        .get("provider")
        .and_then(|v| v.as_str())
        .unwrap_or("pollinations")
        .to_string();
    let api_key = get_api_key();

    let (songs_opt, telemetry, err_opt) = match provider.as_str() {
        "gemini" => fetch_from_gemini(client, clean_prompt, &active_model_id, &api_key).await,
        "groq" => {
            fetch_from_openai_compatible(
                client,
                "https://api.groq.com/openai/v1/chat/completions",
                &active_model_id,
                &api_key,
                clean_prompt,
            )
            .await
        }
        "openrouter" => {
            fetch_from_openai_compatible(
                client,
                "https://openrouter.ai/api/v1/chat/completions",
                &active_model_id,
                &api_key,
                clean_prompt,
            )
            .await
        }
        "anthropic" => {
            fetch_from_anthropic(client, clean_prompt, &active_model_id, &api_key).await
        }
        "openai" => {
            fetch_from_openai_compatible(
                client,
                "https://api.openai.com/v1/chat/completions",
                &active_model_id,
                &api_key,
                clean_prompt,
            )
            .await
        }
        _ => fetch_from_pollinations(client, clean_prompt, &active_model_id, &api_key).await,
    };

    let Some(raw_suggestions) = songs_opt.filter(|s| !s.is_empty()) else {
        let fallback_err = if config::is_spanish_system() {
            "El modelo de IA no pudo responder en este momento."
        } else {
            "The AI model could not respond right now."
        };
        return json!({
            "ok": false,
            "error": err_opt.unwrap_or_else(|| fallback_err.to_string()),
            "songs": []
        });
    };

    record_telemetry(&active_model_id, &provider, &telemetry);

    let search_futures = raw_suggestions
        .into_iter()
        .take(8)
        .filter(|item| !item.title.is_empty())
        .map(|item| async move {
            let matched = ytm::search_track(app, &item.title, &item.artist).await;
            (item, matched)
        });

    let mut resolved_songs = Vec::new();
    for (item, matched_opt) in futures_util::future::join_all(search_futures).await {
        if let Some(matched) = matched_opt {
            if let Some(video_id) = matched
                .get("videoId")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
            {
                let thumbnail = matched
                    .get("thumbnail")
                    .and_then(|v| v.as_str())
                    .map(str::to_string)
                    .unwrap_or_else(|| format!("https://i.ytimg.com/vi/{video_id}/hqdefault.jpg"));
                resolved_songs.push(json!({
                    "videoId": video_id,
                    "title": item.title,
                    "artist": item.artist,
                    "reason": item.reason,
                    "thumbnail": thumbnail
                }));
            }
        }
    }

    let updated_status = get_ai_status(client, state).await;
    if resolved_songs.is_empty() {
        let err_msg = if config::is_spanish_system() {
            "La IA generó recomendaciones, pero no se pudieron resolver en YouTube Music."
        } else {
            "AI generated recommendations, but none could be matched on YouTube Music."
        };
        return json!({
            "ok": false,
            "error": err_msg,
            "provider": provider,
            "model": active_model_id,
            "tokensUsed": telemetry.total_tokens,
            "songs": [],
            "status": updated_status
        });
    }

    json!({
        "ok": true,
        "provider": provider,
        "model": active_model_id,
        "tokensUsed": telemetry.total_tokens,
        "songs": resolved_songs,
        "status": updated_status
    })
}

fn header_u64(headers: &reqwest::header::HeaderMap, name: &str) -> Option<u64> {
    headers
        .get(name)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().parse::<u64>().ok())
}

fn header_str(headers: &reqwest::header::HeaderMap, name: &str) -> Option<String> {
    headers
        .get(name)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string())
}

async fn fetch_from_gemini(
    client: &reqwest::Client,
    prompt: &str,
    model: &str,
    api_key: &str,
) -> (Option<Vec<SongSuggestion>>, ApiCallTelemetry, Option<String>) {
    let mut telemetry = ApiCallTelemetry::default();
    let is_es = config::is_spanish_system();
    if api_key.is_empty() {
        return (
            None,
            telemetry,
            Some(
                if is_es {
                    "Configura tu API Key de Gemini primero."
                } else {
                    "Configure your Gemini API Key first."
                }
                .to_string(),
            ),
        );
    }

    let clean_model = model.replace("models/", "");
    let url = format!(
        "https://generativelanguage.googleapis.com/v1beta/models/{clean_model}:generateContent"
    );
    let payload = json!({
        "systemInstruction": {
            "parts": [{ "text": system_instruction() }]
        },
        "contents": [{
            "role": "user",
            "parts": [{ "text": prompt }]
        }],
        "generationConfig": {
            "temperature": 0.7,
            "maxOutputTokens": 4096,
            "responseMimeType": "application/json"
        }
    });

    let start = Instant::now();
    let Ok(resp) = client
        .post(&url)
        .header("x-goog-api-key", api_key)
        .timeout(Duration::from_secs(25))
        .json(&payload)
        .send()
        .await
    else {
        return (
            None,
            telemetry,
            Some(
                if is_es {
                    "Sin conexión con Google Gemini."
                } else {
                    "Connection to Google Gemini failed."
                }
                .to_string(),
            ),
        );
    };

    telemetry.latency_ms = start.elapsed().as_millis() as u64;
    let status_code = resp.status();
    telemetry.service_tier = header_str(resp.headers(), "x-gemini-service-tier")
        .unwrap_or_else(|| "standard".to_string());

    let root = resp.json::<Value>().await.unwrap_or_else(|_| json!({}));
    if !status_code.is_success() {
        let api_err = root
            .pointer("/error/message")
            .and_then(|v| v.as_str())
            .map(str::to_string)
            .unwrap_or_else(|| format!("HTTP {}", status_code.as_u16()));
        return (None, telemetry, Some(format!("Gemini: {api_err}")));
    }

    let usage = root.get("usageMetadata");
    telemetry.prompt_tokens = usage
        .and_then(|u| u.get("promptTokenCount"))
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    telemetry.completion_tokens = usage
        .and_then(|u| u.get("candidatesTokenCount"))
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    telemetry.reasoning_tokens = usage
        .and_then(|u| u.get("thoughtsTokenCount"))
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    telemetry.total_tokens = usage
        .and_then(|u| u.get("totalTokenCount"))
        .and_then(|v| v.as_u64())
        .unwrap_or(telemetry.prompt_tokens + telemetry.completion_tokens + telemetry.reasoning_tokens);
    if let Some(tier) = usage.and_then(|u| u.get("serviceTier")).and_then(|v| v.as_str()) {
        telemetry.service_tier = tier.to_string();
    }
    telemetry.model_version = root
        .get("modelVersion")
        .and_then(|v| v.as_str())
        .unwrap_or(&clean_model)
        .to_string();

    let combined_text = root
        .pointer("/candidates/0/content/parts")
        .and_then(|v| v.as_array())
        .map(|parts| {
            parts
                .iter()
                .filter_map(|p| p.get("text").and_then(|v| v.as_str()))
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default();

    if combined_text.is_empty() {
        return (
            None,
            telemetry,
            Some(
                if is_es {
                    "Respuesta vacía de Gemini."
                } else {
                    "Empty response from Gemini."
                }
                .to_string(),
            ),
        );
    }

    match parse_song_array_json(&combined_text) {
        Some(songs) => (Some(songs), telemetry, None),
        None => (
            None,
            telemetry,
            Some(
                if is_es {
                    "Respuesta inválida de Gemini."
                } else {
                    "Invalid response from Gemini."
                }
                .to_string(),
            ),
        ),
    }
}

async fn fetch_from_openai_compatible(
    client: &reqwest::Client,
    endpoint: &str,
    model: &str,
    api_key: &str,
    prompt: &str,
) -> (Option<Vec<SongSuggestion>>, ApiCallTelemetry, Option<String>) {
    let mut telemetry = ApiCallTelemetry::default();
    let is_es = config::is_spanish_system();
    if api_key.is_empty() {
        return (
            None,
            telemetry,
            Some(
                if is_es {
                    "Falta colocar la API Key."
                } else {
                    "API Key required."
                }
                .to_string(),
            ),
        );
    }

    let lower_model = model.to_lowercase();
    let uses_reasoning_params = endpoint.contains("api.openai.com")
        && (lower_model.starts_with("o1")
            || lower_model.starts_with("o3")
            || lower_model.starts_with("o4")
            || lower_model.starts_with("gpt-5"));

    let payload = if uses_reasoning_params {
        json!({
            "model": model,
            "messages": [
                { "role": "system", "content": system_instruction() },
                { "role": "user", "content": prompt }
            ],
            "max_completion_tokens": 2048
        })
    } else {
        json!({
            "model": model,
            "messages": [
                { "role": "system", "content": system_instruction() },
                { "role": "user", "content": prompt }
            ],
            "temperature": 0.7,
            "max_tokens": 2048
        })
    };

    let start = Instant::now();
    let Ok(resp) = client
        .post(endpoint)
        .bearer_auth(api_key)
        .timeout(Duration::from_secs(25))
        .json(&payload)
        .send()
        .await
    else {
        return (
            None,
            telemetry,
            Some(
                if is_es {
                    "Error de red con el proveedor de IA."
                } else {
                    "Network error contacting AI provider."
                }
                .to_string(),
            ),
        );
    };

    telemetry.latency_ms = start.elapsed().as_millis() as u64;
    let status_code = resp.status();
    let headers = resp.headers().clone();
    telemetry.rate_limit_remaining_requests = header_u64(&headers, "x-ratelimit-remaining-requests");
    telemetry.rate_limit_limit_requests = header_u64(&headers, "x-ratelimit-limit-requests");
    telemetry.rate_limit_remaining_tokens = header_u64(&headers, "x-ratelimit-remaining-tokens");
    telemetry.rate_limit_limit_tokens = header_u64(&headers, "x-ratelimit-limit-tokens");
    telemetry.rate_limit_reset = header_str(&headers, "x-ratelimit-reset-requests")
        .or_else(|| header_str(&headers, "x-ratelimit-reset-tokens"))
        .unwrap_or_default();

    let root = resp.json::<Value>().await.unwrap_or_else(|_| json!({}));
    if !status_code.is_success() {
        let api_err = root
            .pointer("/error/message")
            .and_then(|v| v.as_str())
            .map(str::to_string)
            .unwrap_or_else(|| format!("HTTP {}", status_code.as_u16()));
        return (None, telemetry, Some(api_err));
    }

    let usage = root.get("usage");
    telemetry.prompt_tokens = usage
        .and_then(|u| u.get("prompt_tokens"))
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    telemetry.completion_tokens = usage
        .and_then(|u| u.get("completion_tokens"))
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    telemetry.reasoning_tokens = usage
        .and_then(|u| u.pointer("/completion_tokens_details/reasoning_tokens"))
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    telemetry.total_tokens = usage
        .and_then(|u| u.get("total_tokens"))
        .and_then(|v| v.as_u64())
        .unwrap_or(telemetry.prompt_tokens + telemetry.completion_tokens);
    telemetry.service_tier = root
        .get("service_tier")
        .and_then(|v| v.as_str())
        .unwrap_or("api-key")
        .to_string();
    telemetry.model_version = root
        .get("model")
        .and_then(|v| v.as_str())
        .unwrap_or(model)
        .to_string();

    let content = root
        .pointer("/choices/0/message/content")
        .and_then(|v| v.as_str())
        .unwrap_or("");

    match parse_song_array_json(content) {
        Some(songs) => (Some(songs), telemetry, None),
        None => (
            None,
            telemetry,
            Some(
                if is_es {
                    "Formato inválido del modelo."
                } else {
                    "Invalid model output format."
                }
                .to_string(),
            ),
        ),
    }
}

async fn fetch_from_anthropic(
    client: &reqwest::Client,
    prompt: &str,
    model: &str,
    api_key: &str,
) -> (Option<Vec<SongSuggestion>>, ApiCallTelemetry, Option<String>) {
    let mut telemetry = ApiCallTelemetry::default();
    let is_es = config::is_spanish_system();
    if api_key.is_empty() {
        return (
            None,
            telemetry,
            Some(
                if is_es {
                    "Falta colocar la API Key de Anthropic."
                } else {
                    "Anthropic API Key required."
                }
                .to_string(),
            ),
        );
    }

    let payload = json!({
        "model": model,
        "max_tokens": 2048,
        "system": system_instruction(),
        "messages": [{ "role": "user", "content": prompt }]
    });

    let start = Instant::now();
    let Ok(resp) = client
        .post("https://api.anthropic.com/v1/messages")
        .header("x-api-key", api_key)
        .header("anthropic-version", "2023-06-01")
        .timeout(Duration::from_secs(25))
        .json(&payload)
        .send()
        .await
    else {
        return (
            None,
            telemetry,
            Some(
                if is_es {
                    "Sin conexión con Anthropic."
                } else {
                    "Connection to Anthropic failed."
                }
                .to_string(),
            ),
        );
    };

    telemetry.latency_ms = start.elapsed().as_millis() as u64;
    let status_code = resp.status();
    let headers = resp.headers().clone();
    telemetry.rate_limit_remaining_requests =
        header_u64(&headers, "anthropic-ratelimit-requests-remaining");
    telemetry.rate_limit_limit_requests = header_u64(&headers, "anthropic-ratelimit-requests-limit");
    telemetry.rate_limit_remaining_tokens =
        header_u64(&headers, "anthropic-ratelimit-tokens-remaining");
    telemetry.rate_limit_limit_tokens = header_u64(&headers, "anthropic-ratelimit-tokens-limit");
    telemetry.rate_limit_reset =
        header_str(&headers, "anthropic-ratelimit-requests-reset").unwrap_or_default();

    let root = resp.json::<Value>().await.unwrap_or_else(|_| json!({}));
    if !status_code.is_success() {
        let api_err = root
            .pointer("/error/message")
            .and_then(|v| v.as_str())
            .map(str::to_string)
            .unwrap_or_else(|| format!("HTTP {}", status_code.as_u16()));
        return (None, telemetry, Some(format!("Anthropic: {api_err}")));
    }

    let usage = root.get("usage");
    telemetry.prompt_tokens = usage
        .and_then(|u| u.get("input_tokens"))
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    telemetry.completion_tokens = usage
        .and_then(|u| u.get("output_tokens"))
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    telemetry.total_tokens = telemetry.prompt_tokens + telemetry.completion_tokens;
    telemetry.service_tier = "anthropic-api".to_string();
    telemetry.model_version = root
        .get("model")
        .and_then(|v| v.as_str())
        .unwrap_or(model)
        .to_string();

    let text = root
        .pointer("/content/0/text")
        .and_then(|v| v.as_str())
        .unwrap_or("");

    match parse_song_array_json(text) {
        Some(songs) => (Some(songs), telemetry, None),
        None => (
            None,
            telemetry,
            Some(
                if is_es {
                    "Formato inválido de Claude."
                } else {
                    "Invalid Claude response format."
                }
                .to_string(),
            ),
        ),
    }
}

async fn fetch_from_pollinations(
    client: &reqwest::Client,
    prompt: &str,
    model: &str,
    api_key: &str,
) -> (Option<Vec<SongSuggestion>>, ApiCallTelemetry, Option<String>) {
    let mut telemetry = ApiCallTelemetry::default();
    let is_es = config::is_spanish_system();
    let target_model = if model.is_empty() || model == "free-default" {
        "openai-fast"
    } else {
        model
    };

    let attempts: Vec<(&str, &str)> = if !api_key.is_empty() {
        vec![
            ("https://gen.pollinations.ai/v1/chat/completions", target_model),
            ("https://gen.pollinations.ai/v1/chat/completions", "openai"),
            ("https://text.pollinations.ai/openai", target_model),
        ]
    } else {
        vec![
            ("https://text.pollinations.ai/openai", target_model),
            ("https://text.pollinations.ai/openai", "openai"),
            ("https://gen.pollinations.ai/v1/chat/completions", "openai"),
        ]
    };

    let mut last_error: Option<String> = None;
    let mut saw_auth_or_legacy_block = false;

    for (endpoint, attempt_model) in attempts {
        let payload = json!({
            "model": attempt_model,
            "max_tokens": 2048,
            "messages": [
                { "role": "system", "content": system_instruction() },
                { "role": "user", "content": prompt }
            ],
            "temperature": 0.7
        });

        let start = Instant::now();
        let mut req = client
            .post(endpoint)
            .timeout(Duration::from_secs(20))
            .json(&payload);
        if !api_key.is_empty() {
            req = req.bearer_auth(api_key);
        }

        let Ok(resp) = req.send().await else {
            last_error = Some(
                if is_es {
                    "El servidor gratuito de IA no respondió."
                } else {
                    "Free AI server did not respond."
                }
                .to_string(),
            );
            continue;
        };

        telemetry.latency_ms = start.elapsed().as_millis() as u64;
        let status_code = resp.status();
        let headers = resp.headers().clone();

        let root = resp.json::<Value>().await.unwrap_or_else(|_| json!({}));
        if !status_code.is_success() {
            let code = status_code.as_u16();
            if matches!(code, 401 | 402 | 403 | 404 | 410 | 429) {
                saw_auth_or_legacy_block = true;
            }
            let api_err = root
                .pointer("/error/message")
                .or_else(|| root.get("error"))
                .and_then(|v| v.as_str())
                .map(str::to_string)
                .unwrap_or_else(|| format!("HTTP {code}"));
            last_error = Some(api_err);
            continue;
        }

        let usage = root.get("usage");
        telemetry.prompt_tokens = usage
            .and_then(|u| u.get("prompt_tokens"))
            .and_then(|v| v.as_u64())
            .or_else(|| header_u64(&headers, "x-usage-prompt-text-tokens"))
            .unwrap_or(0);
        telemetry.completion_tokens = usage
            .and_then(|u| u.get("completion_tokens"))
            .and_then(|v| v.as_u64())
            .or_else(|| header_u64(&headers, "x-usage-completion-text-tokens"))
            .unwrap_or(0);
        telemetry.total_tokens = usage
            .and_then(|u| u.get("total_tokens"))
            .and_then(|v| v.as_u64())
            .or_else(|| header_u64(&headers, "x-usage-total-tokens"))
            .unwrap_or(telemetry.prompt_tokens + telemetry.completion_tokens);
        telemetry.service_tier = root
            .get("user_tier")
            .and_then(|v| v.as_str())
            .unwrap_or(if api_key.is_empty() { "anonymous" } else { "api-key" })
            .to_string();
        telemetry.model_version = header_str(&headers, "x-model-used")
            .or_else(|| {
                root.get("model")
                    .and_then(|v| v.as_str())
                    .map(str::to_string)
            })
            .unwrap_or_else(|| attempt_model.to_string());

        let content = root
            .pointer("/choices/0/message/content")
            .and_then(|v| v.as_str())
            .unwrap_or("");

        if let Some(songs) = parse_song_array_json(content) {
            return (Some(songs), telemetry, None);
        }

        last_error = Some(
            if is_es {
                "No se pudo interpretar la respuesta de la IA."
            } else {
                "Could not parse AI response."
            }
            .to_string(),
        );
    }

    if api_key.is_empty() && saw_auth_or_legacy_block {
        return (
            None,
            telemetry,
            Some(
                if is_es {
                    "El servidor gratuito sin clave no está disponible ahora. Agrega una API Key (Gemini, Groq, OpenAI, OpenRouter o Pollinations) en Ajustes → Motor IA."
                } else {
                    "The free keyless AI endpoint is currently unavailable. Add an API Key (Gemini, Groq, OpenAI, OpenRouter, or Pollinations) in Settings → AI Engine."
                }
                .to_string(),
            ),
        );
    }

    (None, telemetry, last_error)
}

pub fn parse_song_array_json(raw_text: &str) -> Option<Vec<SongSuggestion>> {
    let trimmed = raw_text.trim();
    let sliced = match (trimmed.find('['), trimmed.rfind(']')) {
        (Some(start), Some(end)) if start <= end => &trimmed[start..=end],
        _ => trimmed,
    };

    let arr: Vec<Value> = serde_json::from_str(sliced).ok()?;
    let mut results = Vec::new();
    for obj in arr {
        let title = obj
            .get("title")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        let artist = obj
            .get("artist")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        let reason = obj
            .get("reason")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if !title.is_empty() && !artist.is_empty() {
            results.push(SongSuggestion {
                title,
                artist,
                reason,
            });
        }
    }

    if results.is_empty() {
        None
    } else {
        Some(results)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_all_supported_providers() {
        assert_eq!(detect_provider(""), "pollinations");
        assert_eq!(detect_provider("pk_test123"), "pollinations");
        assert_eq!(detect_provider("sk_test123"), "pollinations");
        assert_eq!(detect_provider("AIzaSyTest123"), "gemini");
        assert_eq!(detect_provider("AQ.Test123"), "gemini");
        assert_eq!(detect_provider("gsk_abc123"), "groq");
        assert_eq!(detect_provider("sk-or-v1-abc"), "openrouter");
        assert_eq!(detect_provider("sk-ant-api03-abc"), "anthropic");
        assert_eq!(detect_provider("sk-proj-abc"), "openai");
    }

    #[test]
    fn masks_api_keys_safely() {
        assert_eq!(mask_api_key(""), "");
        assert_eq!(mask_api_key("short"), "••••••••");
        assert_eq!(mask_api_key("AIzaSyABCDEF1234"), "••••••••1234");
    }

    #[test]
    fn parses_song_json_wrapped_in_markdown() {
        let raw = "```json\n[{\"title\":\"Nude\",\"artist\":\"Radiohead\",\"reason\":\"Atmospheric late night vibe\"}]\n```";
        let songs = parse_song_array_json(raw).expect("valid songs");
        assert_eq!(songs.len(), 1);
        assert_eq!(songs[0].title, "Nude");
        assert_eq!(songs[0].artist, "Radiohead");
    }

    #[test]
    fn prunes_telemetry_to_seven_most_recent_days() {
        let mut daily = Map::new();
        for day in 1..=10 {
            daily.insert(format!("2026-12-{day:02}"), json!({ "requests": day }));
        }
        let mut root = Map::new();
        root.insert("dailyUsage".to_string(), Value::Object(daily));
        let pruned = prune_old_telemetry(root);
        let kept = pruned.get("dailyUsage").unwrap().as_object().unwrap();
        assert_eq!(kept.len(), 7);
        assert!(kept.contains_key("2026-12-10"));
        assert!(!kept.contains_key("2026-12-01"));
    }
}

//! LLM provider abstraction for AI-assisted operations
//!
//! Supports OpenAI, Anthropic, Ollama, and Mistral as backend providers.
//! API keys are read from environment variables; Ollama requires no key.

use std::{
    cell::RefCell,
    env,
    io::{BufRead, BufReader},
    time::Duration
};

use serde::{Deserialize, Serialize};

use crate::{Result, model_defaults, model_defaults::ModelCatalog};

// ── Test injection hooks ─────────────────────────────────────────────────────

type ChatHook = Box<dyn Fn(&[ChatMessage]) -> Result<ChatResponse>>;

thread_local! {
    static CHAT_HOOK: RefCell<Option<ChatHook>> = const { RefCell::new(None) };
}

/// RAII guard that clears the chat test hook when dropped
pub struct ChatTestHookGuard
{
    _private: ()
}

impl Drop for ChatTestHookGuard
{
    fn drop(&mut self)
    {
        CHAT_HOOK.with(|h| *h.borrow_mut() = None);
    }
}

/// Install a test hook for `LlmClient::chat()` and `LlmClient::chat_stream()`
///
/// When set, the hook intercepts all chat calls and returns the hook's result
/// instead of making real HTTP requests.  The returned guard clears the hook
/// on drop.
pub fn set_chat_test_hook(hook: ChatHook) -> ChatTestHookGuard
{
    CHAT_HOOK.with(|h| *h.borrow_mut() = Some(hook));
    ChatTestHookGuard { _private: () }
}

/// Supported LLM providers
#[derive(Debug, Clone, PartialEq)]
pub enum Provider
{
    OpenAi,
    Anthropic,
    Ollama,
    Mistral
}

impl Provider
{
    /// Parses a provider name string into a `Provider` enum value
    ///
    /// # Errors
    ///
    /// Returns an error if the provider name is not recognized
    pub fn from_name(name: &str) -> Result<Self>
    {
        match name.to_lowercase().as_str()
        {
            | "openai" => Ok(Self::OpenAi),
            | "anthropic" => Ok(Self::Anthropic),
            | "ollama" => Ok(Self::Ollama),
            | "mistral" => Ok(Self::Mistral),
            | _ => Err(anyhow::anyhow!("Unknown provider: {}\nSupported: openai, anthropic, ollama, mistral", name))
        }
    }

    /// Returns the environment variable name that holds the API key for this provider
    ///
    /// Reads from a specific model defaults catalog. Returns `None` if the
    /// provider is not in the catalog or requires no key (Ollama).
    fn api_key_env_var<'a>(&self, catalog: &'a ModelCatalog) -> Option<&'a str>
    {
        model_defaults::get_api_key_env_from_catalog(catalog, self.name())
    }

    /// Detects a provider by checking which API key environment variables are set
    ///
    /// Checks in order: Anthropic, OpenAI, Mistral. Returns the first provider
    /// whose API key is present in the environment. Ollama is not auto-detected
    /// because it requires no key (would always match).
    pub fn detect_from_env(catalog: &ModelCatalog) -> Option<Self>
    {
        let candidates = [Self::Anthropic, Self::OpenAi, Self::Mistral];

        for provider in candidates
        {
            if let Some(env_var) = provider.api_key_env_var(catalog) &&
                env::var(env_var).is_ok() == true
            {
                return Some(provider);
            }
        }

        None
    }

    /// Returns the provider name as a lowercase string
    pub fn name(&self) -> &'static str
    {
        match self
        {
            | Self::OpenAi => "openai",
            | Self::Anthropic => "anthropic",
            | Self::Ollama => "ollama",
            | Self::Mistral => "mistral"
        }
    }

    /// Returns the default model for this provider from a specific catalog
    ///
    /// # Errors
    ///
    /// Returns an error if the provider has no default model configured.
    fn default_model<'a>(&self, catalog: &'a ModelCatalog) -> Result<&'a str>
    {
        model_defaults::get_default_model_from_catalog(catalog, self.name())
            .ok_or_else(|| anyhow::anyhow!("no default model configured for provider '{}'; run slopctl templates --update", self.name()))
    }

    /// Returns the base API endpoint URL for chat completions from a specific catalog
    ///
    /// # Errors
    ///
    /// Returns an error if the provider has no endpoint configured.
    fn endpoint<'a>(&self, catalog: &'a ModelCatalog) -> Result<&'a str>
    {
        model_defaults::get_endpoint_from_catalog(catalog, self.name())
            .ok_or_else(|| anyhow::anyhow!("no endpoint configured for provider '{}'; run slopctl templates --update", self.name()))
    }

    /// Returns the API endpoint URL for listing available models from a specific catalog
    ///
    /// # Errors
    ///
    /// Returns an error if the provider has no models endpoint configured.
    fn models_endpoint<'a>(&self, catalog: &'a ModelCatalog) -> Result<&'a str>
    {
        model_defaults::get_models_endpoint_from_catalog(catalog, self.name())
            .ok_or_else(|| anyhow::anyhow!("no models_endpoint configured for provider '{}'; run slopctl templates --update", self.name()))
    }
}

/// A message in the chat completion request
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatMessage
{
    pub role:    String,
    pub content: String
}

/// Response from a chat completion API call
#[derive(Debug)]
pub struct ChatResponse
{
    /// The assistant's response text
    pub content:       String,
    /// Number of input/prompt tokens consumed
    pub input_tokens:  Option<u64>,
    /// Number of output/completion tokens generated
    pub output_tokens: Option<u64>,
    /// Why the model stopped generating (e.g. "end_turn", "stop", "max_tokens", "length")
    pub stop_reason:   Option<String>
}

/// Client for making LLM API calls
pub struct LlmClient
{
    provider:        Provider,
    model:           String,
    api_key:         Option<String>,
    endpoint:        String,
    models_endpoint: String,
    http:            reqwest::blocking::Client
}

impl std::fmt::Debug for LlmClient
{
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result
    {
        f.debug_struct("LlmClient").field("provider", &self.provider).field("model", &self.model).finish()
    }
}

impl LlmClient
{
    /// Creates a new LLM client for the given provider and model
    ///
    /// Reads the API key from the appropriate environment variable.
    /// Ollama does not require an API key. Resolves the model, endpoint, and
    /// models-listing endpoint from the given model defaults catalog.
    ///
    /// # Arguments
    ///
    /// * `provider` - The LLM provider to use
    /// * `model` - Optional model override; uses provider default if None
    /// * `catalog` - Model defaults catalog to resolve endpoints/model from
    ///
    /// # Errors
    ///
    /// Returns an error if the provider has no endpoint/default model
    /// configured, or if a required API key is not set in the environment
    pub fn new(provider: Provider, model: Option<&str>, catalog: &ModelCatalog) -> Result<Self>
    {
        let api_key = if let Some(env_var) = provider.api_key_env_var(catalog)
        {
            let key = env::var(env_var).map_err(|_| anyhow::anyhow!("{} environment variable not set\nSet it with: export {}=<your-key>", env_var, env_var))?;
            Some(key)
        }
        else
        {
            None
        };

        let model_name = match model
        {
            | Some(m) => m.to_string(),
            | None => provider.default_model(catalog)?.to_string()
        };
        let endpoint = provider.endpoint(catalog)?.to_string();
        let models_endpoint = provider.models_endpoint(catalog)?.to_string();

        let http = reqwest::blocking::Client::builder().user_agent("slopctl").connect_timeout(Duration::from_secs(30)).timeout(Duration::from_secs(300)).build()?;

        Ok(Self { provider, model: model_name, api_key, endpoint, models_endpoint, http })
    }

    /// Sends a chat completion request and returns the response with usage metadata
    ///
    /// Convenience wrapper around `chat_stream` with a no-op callback.
    pub fn chat(&self, messages: &[ChatMessage]) -> Result<ChatResponse>
    {
        let hooked = CHAT_HOOK.with(|h| h.borrow().as_ref().map(|hook| hook(messages)));
        if let Some(result) = hooked
        {
            return result;
        }
        self.chat_stream(messages, |_| {})
    }

    /// Sends a streaming chat completion request, invoking `on_chunk` for each content token
    ///
    /// Returns the accumulated response with full content and usage metadata.
    /// The `on_chunk` callback receives each content fragment as it arrives.
    pub fn chat_stream(&self, messages: &[ChatMessage], mut on_chunk: impl FnMut(&str)) -> Result<ChatResponse>
    {
        let hooked = CHAT_HOOK.with(|h| h.borrow().as_ref().map(|hook| hook(messages)));
        if let Some(result) = hooked
        {
            if let Ok(ref resp) = result
            {
                on_chunk(&resp.content);
            }
            return result;
        }
        match self.provider
        {
            | Provider::Anthropic => self.stream_anthropic(messages, on_chunk),
            | _ => self.stream_openai_compatible(messages, on_chunk)
        }
    }

    /// Returns the provider name for display
    pub fn provider_name(&self) -> &str
    {
        self.provider.name()
    }

    /// Returns the model name for display
    pub fn model_name(&self) -> &str
    {
        &self.model
    }

    /// Queries the provider's API for available models
    ///
    /// Returns a sorted list of model identifier strings.
    /// Each provider has a different response format:
    /// - OpenAI / Mistral: `data[].id`
    /// - Anthropic: `data[].id` (with `x-api-key` auth and `anthropic-version` header)
    /// - Ollama: `models[].name`
    ///
    /// # Errors
    ///
    /// Returns an error if the API call fails or the response cannot be parsed
    pub fn list_models(&self) -> Result<Vec<String>>
    {
        match self.provider
        {
            | Provider::Anthropic => self.list_models_anthropic(),
            | Provider::Ollama => self.list_models_ollama(),
            | _ => self.list_models_openai_compatible()
        }
    }

    /// Lists models via the OpenAI-compatible `/v1/models` endpoint (OpenAI, Mistral)
    fn list_models_openai_compatible(&self) -> Result<Vec<String>>
    {
        let mut request = self.http.get(&self.models_endpoint);

        if let Some(ref key) = self.api_key
        {
            request = request.bearer_auth(key);
        }

        let response = request.send()?;
        let status = response.status();

        if status.is_success() == false
        {
            let error_body = response.text().unwrap_or_default();
            return Err(anyhow::anyhow!("{} API error ({}): {}", self.provider_name(), status, error_body));
        }

        let json: serde_json::Value = response.json()?;
        let mut models: Vec<String> =
            json["data"].as_array().map(|arr| arr.iter().filter_map(|m| m["id"].as_str().map(|s| s.to_string())).collect()).unwrap_or_default();

        models.sort();
        Ok(models)
    }

    /// Lists models via the Anthropic `/v1/models` endpoint
    fn list_models_anthropic(&self) -> Result<Vec<String>>
    {
        let key = self.api_key.as_deref().ok_or_else(|| anyhow::anyhow!("Anthropic API key not set"))?;

        let response = self.http.get(&self.models_endpoint).query(&[("limit", "1000")]).header("x-api-key", key).header("anthropic-version", "2023-06-01").send()?;

        let status = response.status();

        if status.is_success() == false
        {
            let error_body = response.text().unwrap_or_default();
            return Err(anyhow::anyhow!("Anthropic API error ({}): {}", status, error_body));
        }

        let json: serde_json::Value = response.json()?;
        let mut models: Vec<String> =
            json["data"].as_array().map(|arr| arr.iter().filter_map(|m| m["id"].as_str().map(|s| s.to_string())).collect()).unwrap_or_default();

        models.sort();
        Ok(models)
    }

    /// Lists models via the Ollama `/api/tags` endpoint
    fn list_models_ollama(&self) -> Result<Vec<String>>
    {
        let response = self.http.get(&self.models_endpoint).send()?;
        let status = response.status();

        if status.is_success() == false
        {
            let error_body = response.text().unwrap_or_default();
            return Err(anyhow::anyhow!("Ollama API error ({}): {}", status, error_body));
        }

        let json: serde_json::Value = response.json()?;
        let mut models: Vec<String> =
            json["models"].as_array().map(|arr| arr.iter().filter_map(|m| m["name"].as_str().map(|s| s.to_string())).collect()).unwrap_or_default();

        models.sort();
        Ok(models)
    }

    /// Streaming OpenAI-compatible chat completion (OpenAI, Ollama, Mistral)
    fn stream_openai_compatible(&self, messages: &[ChatMessage], mut on_chunk: impl FnMut(&str)) -> Result<ChatResponse>
    {
        let mut body = serde_json::json!({
            "model": self.model,
            "messages": messages,
            "temperature": 0.0,
            "stream": true
        });

        if self.provider == Provider::Ollama
        {
            body["max_tokens"] = serde_json::json!(32768);
        }
        else
        {
            body["max_completion_tokens"] = serde_json::json!(32768);
            body["stream_options"] = serde_json::json!({"include_usage": true});
        }

        let mut request = self.http.post(&self.endpoint).json(&body);

        if let Some(ref key) = self.api_key
        {
            request = request.bearer_auth(key);
        }

        let response = request.send()?;
        let status = response.status();

        if status.is_success() == false
        {
            let error_body = response.text().unwrap_or_default();
            return Err(anyhow::anyhow!("{} API error ({}): {}", self.provider_name(), status, error_body));
        }

        let mut content = String::new();
        let mut input_tokens: Option<u64> = None;
        let mut output_tokens: Option<u64> = None;
        let mut stop_reason: Option<String> = None;

        if self.provider == Provider::Ollama
        {
            let reader = BufReader::new(response);
            for line in reader.lines()
            {
                let line = line?;
                if line.is_empty() == true
                {
                    continue;
                }
                if let Ok(json) = serde_json::from_str::<serde_json::Value>(&line)
                {
                    if let Some(text) = json["message"]["content"].as_str()
                    {
                        content.push_str(text);
                        on_chunk(text);
                    }
                    if json["done"].as_bool() == Some(true)
                    {
                        input_tokens = json["prompt_eval_count"].as_u64();
                        output_tokens = json["eval_count"].as_u64();
                        stop_reason = json["done_reason"].as_str().map(|s| s.to_string());
                    }
                }
            }
        }
        else
        {
            let reader = BufReader::new(response);
            for line in reader.lines()
            {
                let line = line?;
                if line.starts_with("data: ") == false
                {
                    continue;
                }
                let data = &line[6..];
                if data == "[DONE]"
                {
                    break;
                }
                if let Ok(json) = serde_json::from_str::<serde_json::Value>(data)
                {
                    if let Some(text) = json["choices"][0]["delta"]["content"].as_str()
                    {
                        content.push_str(text);
                        on_chunk(text);
                    }
                    if let Some(reason) = json["choices"][0]["finish_reason"].as_str()
                    {
                        stop_reason = Some(reason.to_string());
                    }
                    if let Some(usage) = json["usage"].as_object()
                    {
                        input_tokens = usage.get("prompt_tokens").and_then(|v| v.as_u64());
                        output_tokens = usage.get("completion_tokens").and_then(|v| v.as_u64());
                    }
                }
            }
        }

        Ok(ChatResponse { content, input_tokens, output_tokens, stop_reason })
    }

    /// Streaming Anthropic Messages API
    fn stream_anthropic(&self, messages: &[ChatMessage], mut on_chunk: impl FnMut(&str)) -> Result<ChatResponse>
    {
        let system_msg = messages.iter().find(|m| m.role == "system").map(|m| m.content.as_str()).unwrap_or("");

        let api_messages: Vec<serde_json::Value> =
            messages.iter().filter(|m| m.role != "system").map(|m| serde_json::json!({"role": m.role, "content": m.content})).collect();

        let body = serde_json::json!({
            "model": self.model,
            "max_tokens": 32768,
            "system": system_msg,
            "messages": api_messages,
            "stream": true
        });

        let key = self.api_key.as_deref().ok_or_else(|| anyhow::anyhow!("Anthropic API key not set"))?;

        let response = self
            .http
            .post(&self.endpoint)
            .header("x-api-key", key)
            .header("anthropic-version", "2023-06-01")
            .header("content-type", "application/json")
            .json(&body)
            .send()?;

        let status = response.status();

        if status.is_success() == false
        {
            let error_body = response.text().unwrap_or_default();
            return Err(anyhow::anyhow!("Anthropic API error ({}): {}", status, error_body));
        }

        let mut content = String::new();
        let mut input_tokens: Option<u64> = None;
        let mut output_tokens: Option<u64> = None;
        let mut stop_reason: Option<String> = None;

        let reader = BufReader::new(response);
        for line in reader.lines()
        {
            let line = line?;
            if line.starts_with("data: ") == false
            {
                continue;
            }
            let data = &line[6..];
            if let Ok(json) = serde_json::from_str::<serde_json::Value>(data)
            {
                let event_type = json["type"].as_str().unwrap_or("");
                match event_type
                {
                    | "message_start" =>
                    {
                        input_tokens = json["message"]["usage"]["input_tokens"].as_u64();
                    }
                    | "content_block_delta" =>
                    {
                        if let Some(text) = json["delta"]["text"].as_str()
                        {
                            content.push_str(text);
                            on_chunk(text);
                        }
                    }
                    | "message_delta" =>
                    {
                        output_tokens = json["delta"]["usage"]["output_tokens"].as_u64().or(json["usage"]["output_tokens"].as_u64());
                        stop_reason = json["delta"]["stop_reason"].as_str().map(|s| s.to_string());
                    }
                    | _ =>
                    {}
                }
            }
        }

        Ok(ChatResponse { content, input_tokens, output_tokens, stop_reason })
    }
}

#[cfg(test)] mod tests;

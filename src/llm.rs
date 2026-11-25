//! LLM provider abstraction for AI-assisted operations
//!
//! Supports OpenAI, Anthropic, Ollama, and Mistral as backend providers.
//! API keys are read from environment variables through an injected lookup; Ollama requires no key.

use std::io::{BufRead, BufReader};

use serde::{Deserialize, Serialize};

use crate::{Result, model_defaults, model_defaults::ModelCatalog};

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
    /// whose API key `env` finds. Ollama is not auto-detected because it
    /// requires no key and would always match.
    pub fn detect_from_env(catalog: &ModelCatalog, env: fn(&str) -> Option<String>) -> Option<Self>
    {
        let candidates = [Self::Anthropic, Self::OpenAi, Self::Mistral];

        for provider in candidates
        {
            if let Some(env_var) = provider.api_key_env_var(catalog) &&
                env(env_var).is_some() == true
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
}

/// A message in the chat completion request
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatMessage
{
    pub role:    String,
    pub content: String
}

impl ChatMessage
{
    /// A system message: instructions for the model
    pub fn system(content: impl Into<String>) -> Self
    {
        Self { role: "system".to_string(), content: content.into() }
    }

    /// A user message: the request itself
    pub fn user(content: impl Into<String>) -> Self
    {
        Self { role: "user".to_string(), content: content.into() }
    }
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
    provider: Provider,
    model:    String,
    api_key:  Option<String>,
    endpoint: String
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
    /// Reads the API key from the provider's environment variable through `env`.
    /// Ollama does not require an API key. Resolves the model and the chat
    /// endpoint from the given model defaults catalog.
    ///
    /// # Arguments
    ///
    /// * `provider` - The LLM provider to use
    /// * `model` - Optional model override; uses provider default if None
    /// * `catalog` - Model defaults catalog to resolve endpoints/model from
    /// * `env` - Environment lookup (`TemplateManager.env` in production)
    ///
    /// # Errors
    ///
    /// Returns an error if the provider has no endpoint/default model
    /// configured, or if a required API key is not set in the environment
    pub fn new(provider: Provider, model: Option<&str>, catalog: &ModelCatalog, env: fn(&str) -> Option<String>) -> Result<Self>
    {
        let api_key = if let Some(env_var) = provider.api_key_env_var(catalog)
        {
            let key = env(env_var).ok_or_else(|| anyhow::anyhow!("{} environment variable not set\nSet it with: export {}=<your-key>", env_var, env_var))?;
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

        Ok(Self { provider, model: model_name, api_key, endpoint })
    }

    /// Sends a chat completion request and returns the response with usage metadata
    ///
    /// Convenience wrapper around `chat_stream` with a no-op callback.
    pub fn chat(&self, messages: &[ChatMessage]) -> Result<ChatResponse>
    {
        self.chat_stream(messages, &mut |_| {})
    }

    /// Sends a streaming chat completion request, invoking `on_chunk` for each content token
    ///
    /// Returns the accumulated response with full content and usage metadata.
    /// The `on_chunk` callback receives each content fragment as it arrives.
    pub fn chat_stream(&self, messages: &[ChatMessage], on_chunk: &mut dyn FnMut(&str)) -> Result<ChatResponse>
    {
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

    /// Streaming OpenAI-compatible chat completion (OpenAI, Ollama, Mistral)
    fn stream_openai_compatible(&self, messages: &[ChatMessage], on_chunk: &mut dyn FnMut(&str)) -> Result<ChatResponse>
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

        let mut request = crate::http::client().post(&self.endpoint).json(&body);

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
    fn stream_anthropic(&self, messages: &[ChatMessage], on_chunk: &mut dyn FnMut(&str)) -> Result<ChatResponse>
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

        let response = crate::http::client()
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

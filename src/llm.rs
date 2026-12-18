//! LLM client for AI-assisted operations
//!
//! Every provider detail comes from the model catalog (`model-defaults.yml`): the API format, the
//! endpoint, the API key variable, the default model and the request settings. This module only
//! knows the three wire formats of [`ApiFormat`]. API keys are read through an injected lookup.

use std::io::{BufRead, BufReader};

use serde::{Deserialize, Serialize};

use crate::{
    Result,
    model_defaults::{ApiFormat, ModelCatalog, ProviderEntry}
};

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

impl ChatResponse
{
    /// True when the reply was cut off at the token limit
    pub fn is_truncated(&self) -> bool
    {
        self.stop_reason.as_deref().is_some_and(|reason| matches!(reason, "max_tokens" | "length"))
    }
}

/// Client for making LLM API calls
pub struct LlmClient
{
    provider: ProviderEntry,
    model:    String,
    api_key:  Option<String>
}

impl std::fmt::Debug for LlmClient
{
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result
    {
        f.debug_struct("LlmClient").field("provider", &self.provider.name).field("model", &self.model).finish()
    }
}

impl LlmClient
{
    /// Creates a new LLM client for a provider of the model catalog
    ///
    /// Reads the API key from the provider's `api_key_env` through `env`; a provider without one
    /// needs no key.
    ///
    /// # Arguments
    ///
    /// * `provider` - Name of a provider in `catalog`
    /// * `model` - Optional model override; uses the provider's `default_model` if None
    /// * `catalog` - Model catalog that describes the provider
    /// * `env` - Environment lookup (`TemplateManager.env` in production)
    ///
    /// # Errors
    ///
    /// Returns an error if the catalog has no such provider, or if its API key is not set in the environment
    pub fn new(provider: &str, model: Option<&str>, catalog: &ModelCatalog, env: fn(&str) -> Option<String>) -> Result<Self>
    {
        let provider = catalog.provider(provider)?.clone();
        let api_key = provider
            .api_key_env
            .as_deref()
            .map(|var| env(var).ok_or_else(|| anyhow::anyhow!("{} environment variable not set\nSet it with: export {}=<your-key>", var, var)))
            .transpose()?;
        let model = model.unwrap_or(&provider.default_model).to_string();
        Ok(Self { provider, model, api_key })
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
    /// The request carries the catalog's fixed headers and the API key as the provider's format
    /// expects it. Returns the accumulated response with full content and usage metadata.
    ///
    /// # Errors
    ///
    /// Returns an error if the request fails, the provider answers with an error status, or the
    /// stream cannot be read
    pub fn chat_stream(&self, messages: &[ChatMessage], on_chunk: &mut dyn FnMut(&str)) -> Result<ChatResponse>
    {
        let mut request = crate::http::client().post(&self.provider.endpoint).json(&self.request_body(messages));
        for (name, value) in &self.provider.headers
        {
            request = request.header(name, value);
        }
        if let Some(key) = &self.api_key
        {
            request = match self.provider.api
            {
                | ApiFormat::Anthropic => request.header("x-api-key", key),
                | ApiFormat::OpenAi | ApiFormat::Ollama => request.bearer_auth(key)
            };
        }

        let mut reader = BufReader::new(check_status(request.send()?, &self.provider.name)?);
        match self.provider.api
        {
            | ApiFormat::OpenAi => parse_openai_sse(&mut reader, on_chunk),
            | ApiFormat::Anthropic => parse_anthropic_sse(&mut reader, on_chunk),
            | ApiFormat::Ollama => parse_ollama_stream(&mut reader, on_chunk)
        }
    }

    /// The request body in the provider's format, with the catalog's token limit
    fn request_body(&self, messages: &[ChatMessage]) -> serde_json::Value
    {
        let max_tokens = self.provider.max_tokens;
        match self.provider.api
        {
            | ApiFormat::OpenAi => serde_json::json!({
                "model": self.model,
                "messages": messages,
                "max_completion_tokens": max_tokens,
                "stream": true,
                "stream_options": {"include_usage": true}
            }),
            | ApiFormat::Anthropic =>
            {
                let system = messages.iter().find(|m| m.role == "system").map(|m| m.content.as_str()).unwrap_or("");
                let turns: Vec<&ChatMessage> = messages.iter().filter(|m| m.role != "system").collect();
                serde_json::json!({ "model": self.model, "max_tokens": max_tokens, "system": system, "messages": turns, "stream": true })
            }
            | ApiFormat::Ollama => serde_json::json!({ "model": self.model, "messages": messages, "stream": true, "options": { "num_predict": max_tokens } })
        }
    }

    /// Returns the provider name for display
    pub fn provider_name(&self) -> &str
    {
        &self.provider.name
    }

    /// Returns the model name for display
    pub fn model_name(&self) -> &str
    {
        &self.model
    }
}

/// Returns the response of a successful request, otherwise an error with the provider's error body
///
/// # Errors
///
/// Returns `<label> API error (<status>): <body>` for a non-success status
fn check_status(response: reqwest::blocking::Response, label: &str) -> Result<reqwest::blocking::Response>
{
    let status = response.status();
    require!(status.is_success() == true, Err(anyhow::anyhow!("{} API error ({}): {}", label, status, response.text().unwrap_or_default())));
    Ok(response)
}

/// Calls `on_json` for every JSON payload of a server-sent event stream, up to a `[DONE]` event
///
/// Lines that are not `data:` events and payloads that are not JSON are skipped.
///
/// # Errors
///
/// Returns an error if a line cannot be read
fn for_each_sse_json(reader: &mut dyn BufRead, on_json: &mut dyn FnMut(&serde_json::Value)) -> Result<()>
{
    for line in reader.lines()
    {
        let line = line?;
        if let Some(data) = line.strip_prefix("data: ")
        {
            if data == "[DONE]"
            {
                break;
            }
            if let Ok(json) = serde_json::from_str::<serde_json::Value>(data)
            {
                on_json(&json);
            }
        }
    }
    Ok(())
}

/// Reads an Ollama stream: one JSON object per line, the last one (`done`) with usage
///
/// # Errors
///
/// Returns an error if a line cannot be read
fn parse_ollama_stream(reader: &mut dyn BufRead, on_chunk: &mut dyn FnMut(&str)) -> Result<ChatResponse>
{
    let mut response = ChatResponse { content: String::new(), input_tokens: None, output_tokens: None, stop_reason: None };
    for line in reader.lines()
    {
        let line = line?;
        if let Ok(json) = serde_json::from_str::<serde_json::Value>(&line)
        {
            if let Some(text) = json["message"]["content"].as_str()
            {
                response.content.push_str(text);
                on_chunk(text);
            }
            if json["done"].as_bool() == Some(true)
            {
                response.input_tokens = json["prompt_eval_count"].as_u64();
                response.output_tokens = json["eval_count"].as_u64();
                response.stop_reason = json["done_reason"].as_str().map(str::to_string);
            }
        }
    }
    Ok(response)
}

/// Reads a Chat Completions event stream: content deltas, finish reason, usage
///
/// # Errors
///
/// Returns an error if a line cannot be read
fn parse_openai_sse(reader: &mut dyn BufRead, on_chunk: &mut dyn FnMut(&str)) -> Result<ChatResponse>
{
    let mut response = ChatResponse { content: String::new(), input_tokens: None, output_tokens: None, stop_reason: None };
    for_each_sse_json(reader, &mut |json| {
        if let Some(text) = json["choices"][0]["delta"]["content"].as_str()
        {
            response.content.push_str(text);
            on_chunk(text);
        }
        if let Some(reason) = json["choices"][0]["finish_reason"].as_str()
        {
            response.stop_reason = Some(reason.to_string());
        }
        if let Some(usage) = json["usage"].as_object()
        {
            response.input_tokens = usage.get("prompt_tokens").and_then(|v| v.as_u64());
            response.output_tokens = usage.get("completion_tokens").and_then(|v| v.as_u64());
        }
    })?;
    Ok(response)
}

/// Reads an Anthropic Messages event stream: typed events for start (input usage), deltas and the stop
///
/// # Errors
///
/// Returns an error if a line cannot be read
fn parse_anthropic_sse(reader: &mut dyn BufRead, on_chunk: &mut dyn FnMut(&str)) -> Result<ChatResponse>
{
    let mut response = ChatResponse { content: String::new(), input_tokens: None, output_tokens: None, stop_reason: None };
    for_each_sse_json(reader, &mut |json| match json["type"].as_str().unwrap_or("")
    {
        | "message_start" => response.input_tokens = json["message"]["usage"]["input_tokens"].as_u64(),
        | "content_block_delta" =>
        {
            if let Some(text) = json["delta"]["text"].as_str()
            {
                response.content.push_str(text);
                on_chunk(text);
            }
        }
        | "message_delta" =>
        {
            response.output_tokens = json["delta"]["usage"]["output_tokens"].as_u64().or(json["usage"]["output_tokens"].as_u64());
            response.stop_reason = json["delta"]["stop_reason"].as_str().map(str::to_string);
        }
        | _ =>
        {}
    })?;
    Ok(response)
}

#[cfg(test)] mod tests;

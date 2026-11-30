use super::*;

/// Synthetic model catalog covering the real `Provider` enum's supported
/// providers, for tests exercising catalog-driven resolution against the
/// real provider names (`openai`, `anthropic`, `ollama`, `mistral`).
fn test_catalog() -> ModelCatalog
{
    model_defaults::parse_model_catalog(
        r#"
version: 1
providers:
  - name: openai
    api_key_env: OPENAI_API_KEY
    endpoint: https://api.openai.com/v1/chat/completions
    models_endpoint: https://api.openai.com/v1/models
    default_model: test-openai-model
  - name: anthropic
    api_key_env: ANTHROPIC_API_KEY
    endpoint: https://api.anthropic.com/v1/messages
    models_endpoint: https://api.anthropic.com/v1/models
    default_model: test-anthropic-model
  - name: ollama
    endpoint: http://localhost:11434/api/chat
    models_endpoint: http://localhost:11434/api/tags
    default_model: test-ollama-model
  - name: mistral
    api_key_env: MISTRAL_API_KEY
    endpoint: https://api.mistral.ai/v1/chat/completions
    models_endpoint: https://api.mistral.ai/v1/models
    default_model: test-mistral-model
"#
    )
    .expect("synthetic model catalog should parse")
}

#[test]
fn test_provider_from_name_valid()
{
    assert_eq!(Provider::from_name("openai").expect("parse"), Provider::OpenAi);
    assert_eq!(Provider::from_name("OpenAI").expect("parse"), Provider::OpenAi);
    assert_eq!(Provider::from_name("anthropic").expect("parse"), Provider::Anthropic);
    assert_eq!(Provider::from_name("ollama").expect("parse"), Provider::Ollama);
    assert_eq!(Provider::from_name("mistral").expect("parse"), Provider::Mistral);
    assert_eq!(Provider::from_name("MISTRAL").expect("parse"), Provider::Mistral);
}

#[test]
fn test_provider_from_name_invalid()
{
    let err = Provider::from_name("grok").unwrap_err();
    assert!(err.to_string().contains("Unknown provider") == true);
}

#[test]
fn test_provider_default_model()
{
    let catalog = test_catalog();
    assert!(Provider::OpenAi.default_model(&catalog).expect("configured").is_empty() == false);
    assert!(Provider::Anthropic.default_model(&catalog).expect("configured").is_empty() == false);
    assert!(Provider::Ollama.default_model(&catalog).expect("configured").is_empty() == false);
    assert!(Provider::Mistral.default_model(&catalog).expect("configured").is_empty() == false);
}

#[test]
fn test_provider_api_key_env_var()
{
    let catalog = test_catalog();
    assert_eq!(Provider::OpenAi.api_key_env_var(&catalog), Some("OPENAI_API_KEY"));
    assert_eq!(Provider::Anthropic.api_key_env_var(&catalog), Some("ANTHROPIC_API_KEY"));
    assert_eq!(Provider::Ollama.api_key_env_var(&catalog), None);
    assert_eq!(Provider::Mistral.api_key_env_var(&catalog), Some("MISTRAL_API_KEY"));
}

#[test]
fn test_provider_endpoint()
{
    let catalog = test_catalog();
    assert!(Provider::OpenAi.endpoint(&catalog).expect("configured").contains("openai.com") == true);
    assert!(Provider::Anthropic.endpoint(&catalog).expect("configured").contains("anthropic.com") == true);
    assert!(Provider::Ollama.endpoint(&catalog).expect("configured").contains("localhost") == true);
    assert!(Provider::Mistral.endpoint(&catalog).expect("configured").contains("mistral.ai") == true);
}

#[test]
fn test_chat_message_serde() -> anyhow::Result<()>
{
    let msg = ChatMessage { role: "user".to_string(), content: "hello".to_string() };
    let json = serde_json::to_string(&msg)?;
    let parsed: ChatMessage = serde_json::from_str(&json)?;
    assert_eq!(parsed.role, "user");
    assert_eq!(parsed.content, "hello");
    Ok(())
}

/// Environment without any variables
fn no_env(_: &str) -> Option<String>
{
    None
}

/// Environment in which every provider's API key is set
fn every_key(name: &str) -> Option<String>
{
    name.ends_with("_API_KEY").then(|| "test-key".to_string())
}

#[test]
fn test_llm_client_new_ollama_no_key_required() -> anyhow::Result<()>
{
    let client = LlmClient::new(Provider::Ollama, None, &test_catalog(), no_env)?;
    assert_eq!(client.provider_name(), "ollama");
    assert!(client.model_name().is_empty() == false);
    Ok(())
}

#[test]
fn test_llm_client_new_with_model_override() -> anyhow::Result<()>
{
    let client = LlmClient::new(Provider::Ollama, Some("codellama"), &test_catalog(), no_env)?;
    assert_eq!(client.model_name(), "codellama");
    Ok(())
}

#[test]
fn test_llm_client_missing_api_key()
{
    let result = LlmClient::new(Provider::OpenAi, None, &test_catalog(), no_env);
    assert!(result.is_err_and(|e| e.to_string().contains("OPENAI_API_KEY environment variable not set") == true) == true);
}

#[test]
fn test_llm_client_new_reads_the_api_key_through_the_lookup() -> anyhow::Result<()>
{
    let client = LlmClient::new(Provider::OpenAi, None, &test_catalog(), |name| (name == "OPENAI_API_KEY").then(|| "sk-test".to_string()))?;
    assert_eq!(client.api_key.as_deref(), Some("sk-test"));
    Ok(())
}

#[test]
fn test_provider_name()
{
    assert_eq!(Provider::OpenAi.name(), "openai");
    assert_eq!(Provider::Anthropic.name(), "anthropic");
    assert_eq!(Provider::Ollama.name(), "ollama");
    assert_eq!(Provider::Mistral.name(), "mistral");
}

#[test]
fn test_detect_from_env_anthropic()
{
    let detected = Provider::detect_from_env(&test_catalog(), |name| (name == "ANTHROPIC_API_KEY").then(|| "test-key".to_string()));
    assert_eq!(detected, Some(Provider::Anthropic));
}

#[test]
fn test_detect_from_env_openai()
{
    let detected = Provider::detect_from_env(&test_catalog(), |name| (name == "OPENAI_API_KEY").then(|| "test-key".to_string()));
    assert_eq!(detected, Some(Provider::OpenAi));
}

#[test]
fn test_detect_from_env_none()
{
    assert_eq!(Provider::detect_from_env(&test_catalog(), no_env), None);
}

#[test]
fn test_detect_from_env_prefers_anthropic_then_openai_then_mistral()
{
    assert_eq!(Provider::detect_from_env(&test_catalog(), every_key), Some(Provider::Anthropic));
    let without_anthropic = |name: &str| (name == "OPENAI_API_KEY" || name == "MISTRAL_API_KEY").then(|| "test-key".to_string());
    assert_eq!(Provider::detect_from_env(&test_catalog(), without_anthropic), Some(Provider::OpenAi));
    assert_eq!(Provider::detect_from_env(&test_catalog(), |name| (name == "MISTRAL_API_KEY").then(|| "test-key".to_string())), Some(Provider::Mistral));
}

/// Environment variable the mock catalog names as the API key source
const MOCK_KEY_ENV: &str = "SLOPCTL_TEST_LLM_KEY";

/// Catalog whose providers all talk to `server`; with `keyed`, OpenAI and Anthropic read `MOCK_KEY_ENV`
fn mock_catalog(server: &mockito::Server, keyed: bool) -> ModelCatalog
{
    catalog_at(&server.url(), keyed)
}

/// Catalog whose providers all talk to `url`
fn catalog_at(url: &str, keyed: bool) -> ModelCatalog
{
    let key = if keyed == true
    {
        format!("    api_key_env: {}\n", MOCK_KEY_ENV)
    }
    else
    {
        String::new()
    };
    model_defaults::parse_model_catalog(&format!(
        "version: 1\nproviders:\n  - name: openai\n{key}    endpoint: {url}/openai\n    models_endpoint: {url}/models\n    default_model: gpt-test\n  - name: \
         anthropic\n{key}    endpoint: {url}/anthropic\n    models_endpoint: {url}/models\n    default_model: claude-test\n  - name: ollama\n    endpoint: \
         {url}/ollama\n    models_endpoint: {url}/models\n    default_model: llama-test\n",
        key = key,
        url = url
    ))
    .expect("mock model catalog should parse")
}

/// Client for `provider` on the mock catalog; the environment holds a key in `MOCK_KEY_ENV`
fn mock_client(provider: Provider, server: &mockito::Server, keyed: bool) -> LlmClient
{
    client_at(provider, &server.url(), keyed)
}

/// Client for `provider` talking to `url`
fn client_at(provider: Provider, url: &str, keyed: bool) -> LlmClient
{
    LlmClient::new(provider, None, &catalog_at(url, keyed), |name| (name == MOCK_KEY_ENV).then(|| "test-key".to_string())).expect("mock client should build")
}

fn conversation() -> Vec<ChatMessage>
{
    vec![ChatMessage { role: "system".into(), content: "be brief".into() }, ChatMessage { role: "user".into(), content: "hello".into() }]
}

#[test]
fn test_chat_stream_ollama_collects_chunks_and_usage() -> anyhow::Result<()>
{
    let mut server = mockito::Server::new();
    let body = "{\"message\":{\"content\":\"Hel\"},\"done\":false}\n\nnot \
                json\n{\"message\":{\"content\":\"lo\"},\"done\":false}\n{\"done\":true,\"prompt_eval_count\":7,\"eval_count\":3,\"done_reason\":\"stop\"}\n";
    let chat = server
        .mock("POST", "/ollama")
        .match_body(mockito::Matcher::PartialJson(serde_json::json!({ "model": "llama-test", "stream": true, "max_tokens": 32768 })))
        .with_body(body)
        .expect(1)
        .create();

    let mut chunks = Vec::new();
    let response = mock_client(Provider::Ollama, &server, false).chat_stream(&conversation(), &mut |chunk| chunks.push(chunk.to_string()))?;

    assert_eq!(chunks, vec!["Hel", "lo"], "empty and malformed lines are skipped");
    assert_eq!(response.content, "Hello");
    assert_eq!((response.input_tokens, response.output_tokens, response.stop_reason.as_deref()), (Some(7), Some(3), Some("stop")));
    chat.assert();
    Ok(())
}

#[test]
fn test_chat_stream_openai_reads_server_sent_events_until_done() -> anyhow::Result<()>
{
    let mut server = mockito::Server::new();
    let body = ": keep-alive\ndata: {\"choices\":[{\"delta\":{\"content\":\"Hel\"}}]}\ndata: \
                {\"choices\":[{\"delta\":{\"content\":\"lo\"},\"finish_reason\":\"length\"}]}\ndata: not json\ndata: \
                {\"choices\":[],\"usage\":{\"prompt_tokens\":5,\"completion_tokens\":2}}\ndata: [DONE]\ndata: {\"choices\":[{\"delta\":{\"content\":\"ignored\"}}]}\n";
    let chat = server
        .mock("POST", "/openai")
        .match_header("authorization", "Bearer test-key")
        .match_body(mockito::Matcher::PartialJson(serde_json::json!({ "stream": true, "max_completion_tokens": 32768, "stream_options": { "include_usage": true } })))
        .with_body(body)
        .expect(1)
        .create();

    let response = mock_client(Provider::OpenAi, &server, true).chat(&conversation())?;

    assert_eq!(response.content, "Hello", "content after [DONE] is ignored");
    assert_eq!((response.input_tokens, response.output_tokens, response.stop_reason.as_deref()), (Some(5), Some(2), Some("length")));
    chat.assert();
    Ok(())
}

#[test]
fn test_chat_stream_anthropic_reads_typed_events() -> anyhow::Result<()>
{
    let mut server = mockito::Server::new();
    let body = "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":9}}}\ndata: \
                {\"type\":\"content_block_delta\",\"delta\":{\"text\":\"Hi\"}}\ndata: {\"type\":\"content_block_delta\",\"delta\":{\"partial_json\":\"{}\"}}\ndata: \
                {\"type\":\"ping\"}\ndata: not json\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":4}}\n";
    let chat = server
        .mock("POST", "/anthropic")
        .match_header("x-api-key", "test-key")
        .match_header("anthropic-version", "2023-06-01")
        .match_body(mockito::Matcher::PartialJson(serde_json::json!({ "system": "be brief", "messages": [{ "role": "user", "content": "hello" }] })))
        .with_body(body)
        .expect(1)
        .create();

    let mut chunks = Vec::new();
    let response = mock_client(Provider::Anthropic, &server, true).chat_stream(&conversation(), &mut |chunk| chunks.push(chunk.to_string()))?;

    assert_eq!(chunks, vec!["Hi"]);
    assert_eq!((response.input_tokens, response.output_tokens, response.stop_reason.as_deref()), (Some(9), Some(4), Some("end_turn")));
    chat.assert();
    Ok(())
}

#[test]
fn test_chat_stream_reports_provider_errors() -> anyhow::Result<()>
{
    let mut server = mockito::Server::new();
    let _openai = server.mock("POST", "/openai").with_status(500).with_body("upstream down").create();
    let _anthropic = server.mock("POST", "/anthropic").with_status(401).with_body("bad key").create();

    let openai = mock_client(Provider::OpenAi, &server, true).chat(&conversation());
    assert!(openai.is_err_and(|e| e.to_string().contains("openai API error (500 Internal Server Error): upstream down")) == true);

    let anthropic = mock_client(Provider::Anthropic, &server, true).chat(&conversation());
    assert!(anthropic.is_err_and(|e| e.to_string().contains("Anthropic API error (401 Unauthorized): bad key")) == true);

    let unkeyed = mock_client(Provider::Anthropic, &server, false).chat(&conversation());
    assert!(unkeyed.is_err_and(|e| e.to_string().contains("Anthropic API key not set")) == true, "no request without a key");

    Ok(())
}

#[test]
fn test_llm_client_debug_output_hides_the_api_key()
{
    let server = mockito::Server::new();
    let client = mock_client(Provider::OpenAi, &server, true);
    let debug = format!("{:?}", client);
    assert!(debug.contains("gpt-test") == true && debug.contains("OpenAi") == true);
    assert!(debug.contains("test-key") == false, "the API key must never appear in debug output");
}

#[test]
fn test_detect_from_env_skips_providers_without_a_key_variable()
{
    let server = mockito::Server::new();
    assert!(Provider::detect_from_env(&mock_catalog(&server, false), every_key).is_none() == true, "providers without api_key_env are never detected");
}

#[test]
fn test_llm_client_new_reports_providers_missing_from_the_catalog()
{
    let server = mockito::Server::new();
    let catalog = mock_catalog(&server, false);

    let no_model = LlmClient::new(Provider::Mistral, None, &catalog, no_env);
    assert!(no_model.is_err_and(|e| e.to_string().contains("no default model configured for provider 'mistral'")) == true);

    let no_endpoint = LlmClient::new(Provider::Mistral, Some("mistral-test"), &catalog, no_env);
    assert!(no_endpoint.is_err_and(|e| e.to_string().contains("no endpoint configured for provider 'mistral'")) == true);
}

#[test]
fn test_chat_stream_reports_refused_connections_for_every_format()
{
    // A closed port; a dropped mockito server would keep answering, because mockito pools its servers.
    let closed = "http://127.0.0.1:1";
    for client in [client_at(Provider::OpenAi, closed, true), client_at(Provider::Anthropic, closed, true), client_at(Provider::Ollama, closed, false)]
    {
        assert!(client.chat(&conversation()).is_err() == true, "{} must report a refused connection", client.provider_name());
    }
}

#[test]
fn test_chat_stream_reports_unreadable_stream_lines()
{
    let mut server = mockito::Server::new();
    let broken: &[u8] = b"data: \xff\xfe\n";
    for path in ["/openai", "/anthropic", "/ollama"]
    {
        server.mock("POST", path).with_body(broken).create();
    }

    for client in [mock_client(Provider::OpenAi, &server, true), mock_client(Provider::Anthropic, &server, true), mock_client(Provider::Ollama, &server, false)]
    {
        assert!(client.chat(&conversation()).is_err() == true, "{} must report a line that is not UTF-8", client.provider_name());
    }
}

#[test]
fn test_parse_openai_sse_stops_at_done_and_skips_noise() -> anyhow::Result<()>
{
    let stream = b": keep-alive\ndata: not json\ndata: {\"choices\":[{\"delta\":{\"content\":\"Hel\"}}]}\n\
data: {\"choices\":[{\"delta\":{\"content\":\"lo\"},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":3,\"completion_tokens\":2}}\n\
data: [DONE]\ndata: {\"choices\":[{\"delta\":{\"content\":\" ignored\"}}]}\n";
    let mut chunks = Vec::new();
    let response = parse_openai_sse(&mut &stream[..], &mut |chunk| chunks.push(chunk.to_string()))?;
    assert_eq!(response.content, "Hello");
    assert_eq!(chunks, ["Hel", "lo"]);
    assert_eq!((response.input_tokens, response.output_tokens, response.stop_reason.as_deref()), (Some(3), Some(2), Some("stop")));
    Ok(())
}

#[test]
fn test_parse_anthropic_sse_reads_typed_events() -> anyhow::Result<()>
{
    let stream = b"event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":7}}}\n\
data: {\"type\":\"content_block_delta\",\"delta\":{\"text\":\"Hi\"}}\ndata: {\"type\":\"ping\"}\n\
data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":1}}\n";
    let response = parse_anthropic_sse(&mut &stream[..], &mut |_| {})?;
    assert_eq!(response.content, "Hi");
    assert_eq!((response.input_tokens, response.output_tokens, response.stop_reason.as_deref()), (Some(7), Some(1), Some("end_turn")));
    Ok(())
}

#[test]
fn test_parse_ollama_stream_reads_json_lines() -> anyhow::Result<()>
{
    let stream = b"{\"message\":{\"content\":\"Ok\"},\"done\":false}\n\nnot json\n{\"done\":true,\"prompt_eval_count\":5,\"eval_count\":1,\"done_reason\":\"stop\"}\n";
    let response = parse_ollama_stream(&mut &stream[..], &mut |_| {})?;
    assert_eq!(response.content, "Ok");
    assert_eq!((response.input_tokens, response.output_tokens, response.stop_reason.as_deref()), (Some(5), Some(1), Some("stop")));
    assert!(parse_ollama_stream(&mut &b"\xff\xfe\n"[..], &mut |_| {}).is_err() == true, "an unreadable line is an error");
    Ok(())
}

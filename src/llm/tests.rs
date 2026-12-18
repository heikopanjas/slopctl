use super::*;
use crate::model_defaults;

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

/// Environment variable the mock catalog names as the API key source
const MOCK_KEY_ENV: &str = "SLOPCTL_TEST_LLM_KEY";

/// Environment that holds a key in `MOCK_KEY_ENV`
fn mock_env(name: &str) -> Option<String>
{
    (name == MOCK_KEY_ENV).then(|| "test-key".to_string())
}

/// Catalog with one provider per API format, all talking to `url`
///
/// With `keyed`, `fake-chat` and `fake-messages` read `MOCK_KEY_ENV`; `fake-local` never needs a key.
/// `fake-messages` sends a fixed version header.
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
        "version: 1\nproviders:\n  - name: fake-chat\n    api: openai\n{key}    endpoint: {url}/chat\n    models_endpoint: {url}/models\n    default_model: \
         chat-test\n    max_tokens: 1024\n  - name: fake-messages\n    api: anthropic\n{key}    endpoint: {url}/messages\n    models_endpoint: {url}/models\n    \
         default_model: messages-test\n    max_tokens: 2048\n    headers:\n      fake-version: '7'\n  - name: fake-local\n    api: ollama\n    endpoint: \
         {url}/local\n    models_endpoint: {url}/models\n    default_model: local-test\n    max_tokens: 512\n"
    ))
    .expect("mock model catalog should parse")
}

/// Client for `provider` on the mock catalog at `server`
fn mock_client(provider: &str, server: &mockito::Server, keyed: bool) -> LlmClient
{
    client_at(provider, &server.url(), keyed)
}

/// Client for `provider` talking to `url`
fn client_at(provider: &str, url: &str, keyed: bool) -> LlmClient
{
    LlmClient::new(provider, None, &catalog_at(url, keyed), mock_env).expect("mock client should build")
}

fn conversation() -> Vec<ChatMessage>
{
    vec![ChatMessage::system("be brief"), ChatMessage::user("hello")]
}

#[test]
fn test_llm_client_new_resolves_everything_from_the_catalog() -> anyhow::Result<()>
{
    let catalog = catalog_at("http://127.0.0.1:1", true);

    let client = LlmClient::new("fake-chat", None, &catalog, mock_env)?;
    assert_eq!((client.provider_name(), client.model_name(), client.api_key.as_deref()), ("fake-chat", "chat-test", Some("test-key")));

    let local = LlmClient::new("fake-local", Some("other-model"), &catalog, no_env)?;
    assert_eq!((local.model_name(), local.api_key.as_deref()), ("other-model", None), "a model override wins; no key variable, no key");

    let missing_key = LlmClient::new("fake-chat", None, &catalog, no_env);
    assert!(missing_key.is_err_and(|e| e.to_string().contains("SLOPCTL_TEST_LLM_KEY environment variable not set")) == true);

    let unknown = LlmClient::new("nope", None, &catalog, mock_env);
    assert!(unknown.is_err_and(|e| e.to_string().contains("Unknown provider 'nope'. Providers in model-defaults.yml: fake-chat, fake-messages, fake-local")) == true);
    Ok(())
}

#[test]
fn test_chat_stream_ollama_format_collects_chunks_and_usage() -> anyhow::Result<()>
{
    let mut server = mockito::Server::new();
    let body = "{\"message\":{\"content\":\"Hel\"},\"done\":false}\n\nnot \
                json\n{\"message\":{\"content\":\"lo\"},\"done\":false}\n{\"done\":true,\"prompt_eval_count\":7,\"eval_count\":3,\"done_reason\":\"stop\"}\n";
    let chat = server
        .mock("POST", "/local")
        .match_header("authorization", mockito::Matcher::Missing)
        .match_body(mockito::Matcher::PartialJson(serde_json::json!({ "model": "local-test", "stream": true, "options": { "num_predict": 512 } })))
        .with_body(body)
        .expect(1)
        .create();

    let mut chunks = Vec::new();
    let response = mock_client("fake-local", &server, false).chat_stream(&conversation(), &mut |chunk| chunks.push(chunk.to_string()))?;

    assert_eq!(chunks, vec!["Hel", "lo"], "empty and malformed lines are skipped");
    assert_eq!(response.content, "Hello");
    assert_eq!((response.input_tokens, response.output_tokens, response.stop_reason.as_deref()), (Some(7), Some(3), Some("stop")));
    chat.assert();
    Ok(())
}

#[test]
fn test_chat_stream_openai_format_reads_server_sent_events_until_done() -> anyhow::Result<()>
{
    let mut server = mockito::Server::new();
    let body = ": keep-alive\ndata: {\"choices\":[{\"delta\":{\"content\":\"Hel\"}}]}\ndata: \
                {\"choices\":[{\"delta\":{\"content\":\"lo\"},\"finish_reason\":\"length\"}]}\ndata: not json\ndata: \
                {\"choices\":[],\"usage\":{\"prompt_tokens\":5,\"completion_tokens\":2}}\ndata: [DONE]\ndata: {\"choices\":[{\"delta\":{\"content\":\"ignored\"}}]}\n";
    let chat = server
        .mock("POST", "/chat")
        .match_header("authorization", "Bearer test-key")
        .match_body(mockito::Matcher::PartialJson(serde_json::json!({
            "model": "chat-test", "stream": true, "max_completion_tokens": 1024, "stream_options": { "include_usage": true }
        })))
        .with_body(body)
        .expect(1)
        .create();

    let response = mock_client("fake-chat", &server, true).chat(&conversation())?;

    assert_eq!(response.content, "Hello", "content after [DONE] is ignored");
    assert_eq!((response.input_tokens, response.output_tokens, response.stop_reason.as_deref()), (Some(5), Some(2), Some("length")));
    chat.assert();
    Ok(())
}

#[test]
fn test_chat_stream_anthropic_format_reads_typed_events_and_sends_catalog_headers() -> anyhow::Result<()>
{
    let mut server = mockito::Server::new();
    let body = "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":9}}}\ndata: \
                {\"type\":\"content_block_delta\",\"delta\":{\"text\":\"Hi\"}}\ndata: {\"type\":\"content_block_delta\",\"delta\":{\"partial_json\":\"{}\"}}\ndata: \
                {\"type\":\"ping\"}\ndata: not json\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":4}}\n";
    let chat = server
        .mock("POST", "/messages")
        .match_header("x-api-key", "test-key")
        .match_header("fake-version", "7")
        .match_body(mockito::Matcher::PartialJson(serde_json::json!({
            "model": "messages-test", "max_tokens": 2048, "system": "be brief", "messages": [{ "role": "user", "content": "hello" }]
        })))
        .with_body(body)
        .expect(1)
        .create();

    let mut chunks = Vec::new();
    let response = mock_client("fake-messages", &server, true).chat_stream(&conversation(), &mut |chunk| chunks.push(chunk.to_string()))?;

    assert_eq!(chunks, vec!["Hi"]);
    assert_eq!((response.input_tokens, response.output_tokens, response.stop_reason.as_deref()), (Some(9), Some(4), Some("end_turn")));
    chat.assert();
    Ok(())
}

#[test]
fn test_chat_stream_reports_provider_errors_with_the_catalog_name() -> anyhow::Result<()>
{
    let mut server = mockito::Server::new();
    let _chat = server.mock("POST", "/chat").with_status(500).with_body("upstream down").create();
    let _messages = server.mock("POST", "/messages").match_header("x-api-key", mockito::Matcher::Missing).with_status(401).with_body("no key").create();

    let chat = mock_client("fake-chat", &server, true).chat(&conversation());
    assert!(chat.is_err_and(|e| e.to_string().contains("fake-chat API error (500 Internal Server Error): upstream down")) == true);

    let unkeyed = mock_client("fake-messages", &server, false).chat(&conversation());
    assert!(unkeyed.is_err_and(|e| e.to_string().contains("fake-messages API error (401 Unauthorized): no key")) == true, "without a key variable no key is sent");
    Ok(())
}

#[test]
fn test_llm_client_debug_output_hides_the_api_key()
{
    let client = client_at("fake-chat", "http://127.0.0.1:1", true);
    let debug = format!("{:?}", client);
    assert!(debug.contains("chat-test") == true && debug.contains("fake-chat") == true);
    assert!(debug.contains("test-key") == false, "the API key must never appear in debug output");
}

#[test]
fn test_chat_stream_reports_refused_connections_for_every_format()
{
    // A closed port; a dropped mockito server would keep answering, because mockito pools its servers.
    let closed = "http://127.0.0.1:1";
    for provider in ["fake-chat", "fake-messages", "fake-local"]
    {
        assert!(client_at(provider, closed, true).chat(&conversation()).is_err() == true, "{} must report a refused connection", provider);
    }
}

#[test]
fn test_chat_stream_reports_unreadable_stream_lines()
{
    let mut server = mockito::Server::new();
    let broken: &[u8] = b"data: \xff\xfe\n";
    for path in ["/chat", "/messages", "/local"]
    {
        server.mock("POST", path).with_body(broken).create();
    }

    for provider in ["fake-chat", "fake-messages", "fake-local"]
    {
        assert!(mock_client(provider, &server, true).chat(&conversation()).is_err() == true, "{} must report a line that is not UTF-8", provider);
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

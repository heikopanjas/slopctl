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

#[test]
fn test_llm_client_new_ollama_no_key_required() -> anyhow::Result<()>
{
    let client = LlmClient::new(Provider::Ollama, None, &test_catalog())?;
    assert_eq!(client.provider_name(), "ollama");
    assert!(client.model_name().is_empty() == false);
    Ok(())
}

#[test]
fn test_llm_client_new_with_model_override() -> anyhow::Result<()>
{
    let client = LlmClient::new(Provider::Ollama, Some("codellama"), &test_catalog())?;
    assert_eq!(client.model_name(), "codellama");
    Ok(())
}

#[test]
fn test_llm_client_missing_api_key()
{
    let _lock = crate::test_support::ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let saved = env::var("OPENAI_API_KEY").ok();
    unsafe { env::remove_var("OPENAI_API_KEY") };

    let result = LlmClient::new(Provider::OpenAi, None, &test_catalog());
    assert!(result.is_err() == true);
    assert!(result.unwrap_err().to_string().contains("OPENAI_API_KEY") == true);

    if let Some(key) = saved
    {
        unsafe { env::set_var("OPENAI_API_KEY", key) };
    }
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
    let _lock = crate::test_support::ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let saved_a = env::var("ANTHROPIC_API_KEY").ok();
    let saved_o = env::var("OPENAI_API_KEY").ok();
    let saved_m = env::var("MISTRAL_API_KEY").ok();

    unsafe { env::set_var("ANTHROPIC_API_KEY", "test-key") };
    unsafe { env::remove_var("OPENAI_API_KEY") };
    unsafe { env::remove_var("MISTRAL_API_KEY") };

    let detected = Provider::detect_from_env(&test_catalog());
    assert_eq!(detected, Some(Provider::Anthropic));

    // Restore
    unsafe { env::remove_var("ANTHROPIC_API_KEY") };
    if let Some(k) = saved_a
    {
        unsafe { env::set_var("ANTHROPIC_API_KEY", k) };
    }
    if let Some(k) = saved_o
    {
        unsafe { env::set_var("OPENAI_API_KEY", k) };
    }
    if let Some(k) = saved_m
    {
        unsafe { env::set_var("MISTRAL_API_KEY", k) };
    }
}

#[test]
fn test_detect_from_env_openai()
{
    let _lock = crate::test_support::ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let saved_a = env::var("ANTHROPIC_API_KEY").ok();
    let saved_o = env::var("OPENAI_API_KEY").ok();
    let saved_m = env::var("MISTRAL_API_KEY").ok();

    unsafe { env::remove_var("ANTHROPIC_API_KEY") };
    unsafe { env::set_var("OPENAI_API_KEY", "test-key") };
    unsafe { env::remove_var("MISTRAL_API_KEY") };

    let detected = Provider::detect_from_env(&test_catalog());
    assert_eq!(detected, Some(Provider::OpenAi));

    // Restore
    unsafe { env::remove_var("OPENAI_API_KEY") };
    if let Some(k) = saved_a
    {
        unsafe { env::set_var("ANTHROPIC_API_KEY", k) };
    }
    if let Some(k) = saved_o
    {
        unsafe { env::set_var("OPENAI_API_KEY", k) };
    }
    if let Some(k) = saved_m
    {
        unsafe { env::set_var("MISTRAL_API_KEY", k) };
    }
}

#[test]
fn test_detect_from_env_none()
{
    let _lock = crate::test_support::ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let saved_a = env::var("ANTHROPIC_API_KEY").ok();
    let saved_o = env::var("OPENAI_API_KEY").ok();
    let saved_m = env::var("MISTRAL_API_KEY").ok();

    unsafe { env::remove_var("ANTHROPIC_API_KEY") };
    unsafe { env::remove_var("OPENAI_API_KEY") };
    unsafe { env::remove_var("MISTRAL_API_KEY") };

    let detected = Provider::detect_from_env(&test_catalog());
    assert_eq!(detected, None);

    // Restore
    if let Some(k) = saved_a
    {
        unsafe { env::set_var("ANTHROPIC_API_KEY", k) };
    }
    if let Some(k) = saved_o
    {
        unsafe { env::set_var("OPENAI_API_KEY", k) };
    }
    if let Some(k) = saved_m
    {
        unsafe { env::set_var("MISTRAL_API_KEY", k) };
    }
}

#[test]
fn test_provider_models_endpoint()
{
    let catalog = test_catalog();
    assert_eq!(Provider::OpenAi.models_endpoint(&catalog).expect("configured"), "https://api.openai.com/v1/models");
    assert_eq!(Provider::Anthropic.models_endpoint(&catalog).expect("configured"), "https://api.anthropic.com/v1/models");
    assert_eq!(Provider::Ollama.models_endpoint(&catalog).expect("configured"), "http://localhost:11434/api/tags");
    assert_eq!(Provider::Mistral.models_endpoint(&catalog).expect("configured"), "https://api.mistral.ai/v1/models");
}

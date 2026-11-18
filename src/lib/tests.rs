#[test]
fn test_require_passes_when_true()
{
    fn check(val: bool) -> Option<&'static str>
    {
        require!(val == true, None);
        Some("ok")
    }
    assert_eq!(check(true), Some("ok"));
}

#[test]
fn test_require_returns_when_false()
{
    fn check(val: bool) -> Option<&'static str>
    {
        require!(val == true, None);
        Some("ok")
    }
    assert_eq!(check(false), None);
}

#[test]
fn test_require_with_result() -> anyhow::Result<()>
{
    fn validate(name: &str) -> crate::Result<()>
    {
        require!(name.is_empty() == false, Err(anyhow::anyhow!("name must not be empty")));
        Ok(())
    }
    assert!(validate("hello").is_ok() == true);
    assert!(validate("").is_err() == true);
    Ok(())
}

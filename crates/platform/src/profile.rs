/// Names a second, separate copy, so that a version under development never
/// touches the settings or the service of the one in daily use.
const VARIABLE: &str = "SHADOWCUT_PROFILE";
const APP_NAME: &str = "ShadowCut";

/// What this copy of the program calls its folders, its service and itself:
/// `ShadowCut`, or `ShadowCut.Test` for a profile named `Test`.
pub fn app_name() -> String {
    name_for(std::env::var(VARIABLE).ok().as_deref())
}

fn name_for(profile: Option<&str>) -> String {
    // The name becomes part of paths.
    let profile: String = profile
        .unwrap_or_default()
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect();
    if profile.is_empty() {
        APP_NAME.to_owned()
    } else {
        format!("{APP_NAME}.{profile}")
    }
}

#[cfg(test)]
mod tests {
    use super::name_for;

    #[test]
    fn separates_only_named_profiles() {
        assert_eq!(name_for(None), "ShadowCut");
        assert_eq!(name_for(Some("")), "ShadowCut");
        assert_eq!(name_for(Some("Test")), "ShadowCut.Test");
        assert_eq!(name_for(Some(r"..\Test 2")), "ShadowCut.Test2");
    }
}

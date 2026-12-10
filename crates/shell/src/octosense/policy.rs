/// Optional background work is enabled explicitly for this invocation.
pub fn requested(flag: &str) -> bool {
    std::env::args().any(|arg| arg == flag)
}

/// Select the shell for the build target, including when cross-compiling.
pub fn startup_style() -> crate::desktop::DesktopStyle {
    // Rust reports Linux for OpenHarmony. This phone port starts in iOS style.
    let os = if cfg!(target_env = "ohos") { "openharmony" } else { std::env::consts::OS };
    startup_style_for_os(os, crate::MOBILE_ONLY)
}

fn startup_style_for_os(target_os: &str, mobile_only: bool) -> crate::desktop::DesktopStyle {
    use crate::desktop::DesktopStyle;
    if target_os == "openharmony" { return DesktopStyle::Ios; }
    if mobile_only { return DesktopStyle::Android; }
    match target_os {
        "android" => DesktopStyle::Android,
        "ios" => DesktopStyle::Ios,
        // On a Mac the shell looks like one; elsewhere it keeps its own identity.
        "macos" => DesktopStyle::Macos,
        _ => DesktopStyle::OctoSense,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desktop::DesktopStyle;

    #[test]
    fn mobile_targets_start_with_their_touch_shell() {
        assert_eq!(startup_style_for_os("android", false), DesktopStyle::Android);
        assert_eq!(startup_style_for_os("ios", false), DesktopStyle::Ios);
    }

    #[test]
    fn the_openharmony_phone_uses_ios_style() {
        assert_eq!(startup_style_for_os("openharmony", true), DesktopStyle::Ios);
    }

    #[test]
    fn other_standalone_builds_keep_the_android_style() {
        for target_os in ["android", "ios", "macos", "linux", "windows"] {
            assert_eq!(startup_style_for_os(target_os, true), DesktopStyle::Android);
        }
    }

    #[test]
    fn a_mac_starts_with_the_mac_style() {
        assert_eq!(startup_style_for_os("macos", false), DesktopStyle::Macos);
    }

    #[test]
    fn other_desktops_and_the_web_start_with_octosense() {
        for target_os in ["windows", "linux", "freebsd", "unknown"] {
            assert_eq!(startup_style_for_os(target_os, false), DesktopStyle::OctoSense);
        }
    }
}

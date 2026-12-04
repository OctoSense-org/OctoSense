//! The one place the standalone-shell condition is written — and the host's
//! build id.
//!
//! `mobile_only` is set for Android builds (cargo-makepad passes no features,
//! and a Cargo feature cannot be target-conditional) and for any build with
//! `--features mobile-only`. Code reads it as `#[cfg(mobile_only)]` /
//! `cfg!(mobile_only)`, never as the feature or the target directly.
// Rust links the Home cdylib without Clang's default runtime libraries. The
// Makepad compute backend uses compiler-rt's __clear_cache on AArch64.
fn link_ohos_builtins() {
    let compiler = std::env::var_os("RUSTC_LINKER")
        .or_else(|| std::env::var_os("CC_aarch64_unknown_linux_ohos"))
        .unwrap_or_else(|| "aarch64-unknown-linux-ohos-clang".into());
    let output = std::process::Command::new(compiler)
        .arg("-print-libgcc-file-name")
        .output()
        .expect("query the OpenHarmony NDK compiler runtime");
    let archive = std::str::from_utf8(&output.stdout).expect("compiler runtime path").trim();
    assert!(output.status.success() && std::path::Path::new(archive).is_file(),
            "OpenHarmony NDK did not provide its compiler runtime");
    println!("cargo:rustc-link-arg={archive}");
    println!("cargo:rustc-link-arg=-Wl,-z,defs");
    println!("cargo:rustc-link-arg=-Wl,--gc-sections");
    println!("cargo:rustc-link-arg=-Wl,--icf=safe");
    println!("cargo:rustc-link-arg=-Wl,-O2");
}

fn main() {
    println!("cargo:rustc-check-cfg=cfg(mobile_only)");
    let feature = std::env::var_os("CARGO_FEATURE_MOBILE_ONLY").is_some();
    println!("cargo:rustc-check-cfg=cfg(native_mobile)");
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if target_env == "ohos" && std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("aarch64") {
        link_ohos_builtins();
    }
    // OpenHarmony is Linux with target_env=ohos; it cannot host desktop processes.
    let native_mobile = target_os == "android" || target_os == "ios" || target_env == "ohos";
    if native_mobile {
        println!("cargo:rustc-cfg=native_mobile");
    }
    if feature || target_os == "android" || target_env == "ohos" {
        println!("cargo:rustc-cfg=mobile_only");
    }
    // The host's build id: the second this build was configured, as digits.
    // A hosted AppCard pins its card approvals to the runtime it admitted
    // them under; when the host is a NEW build the store is archived once
    // for re-admission (`octosense_appcard::reapprove_cards_for_host_build`),
    // which is why any source change has to yield a new id.
    let build_id = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    println!("cargo:rustc-env=OCTOSENSE_BUILD_ID={build_id}");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src");
    println!("cargo:rerun-if-changed=../apps");
    println!("cargo:rerun-if-changed=../Cargo.lock");
}

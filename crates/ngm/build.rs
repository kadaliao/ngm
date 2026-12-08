// With the `x264` feature: builds the libx264 shim and links libx264
// statically (Homebrew's, or the one under X264_PREFIX).
fn main() {
    println!("cargo:rerun-if-changed=src/encode/x264_shim.c");
    println!("cargo:rerun-if-env-changed=X264_PREFIX");
    if std::env::var_os("CARGO_FEATURE_X264").is_none() {
        return;
    }
    let prefix = std::env::var("X264_PREFIX").unwrap_or_else(|_| "/opt/homebrew/opt/x264".into());
    cc::Build::new().file("src/encode/x264_shim.c").include(format!("{prefix}/include")).opt_level(2).compile("x264_shim");
    // Name the archive itself: given a search path, ld would take the dylib beside it.
    println!("cargo:rustc-link-arg={prefix}/lib/libx264.a");
}

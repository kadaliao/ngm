// The embedded runtime as QuickJS bytecode; with the `x264` feature, the
// libx264 shim, and libx264 linked statically (Homebrew's, or the one
// under X264_PREFIX).
fn main() {
    runtime_bytecode();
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

/// runtime.js compiled by the same QuickJS the binary has: an instance
/// loads it in about a millisecond, where parsing it took 12 to 17.
fn runtime_bytecode() {
    use rquickjs::{Context, Module, Runtime, WriteOptions};
    println!("cargo:rerun-if-changed=src/script/runtime.js");
    let source = std::fs::read_to_string("src/script/runtime.js").expect("reading src/script/runtime.js");
    let runtime = Runtime::new().expect("a QuickJS runtime");
    let context = Context::full(&runtime).expect("a QuickJS context");
    let bytes = context
        .with(|ctx| Module::declare(ctx.clone(), "ngm:runtime", source).and_then(|m| m.write(WriteOptions { strip_source: true, ..Default::default() })))
        .expect("compiling runtime.js");
    let out = std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("runtime.qjsbc");
    std::fs::write(out, bytes).expect("writing the runtime's bytecode");
}

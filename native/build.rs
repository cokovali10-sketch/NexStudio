use std::env;

fn main() {
    println!("cargo::rustc-check-cfg=cfg(has_native)");
    println!("cargo::rustc-check-cfg=cfg(no_native)");
    let mut build = cc::Build::new();
    build.cpp(true);
    build.file("src/frustum.cpp");
    build.flag_if_supported("-std=c++17");
    build.flag_if_supported("-O3");
    build.flag_if_supported("-fno-exceptions");
    build.flag_if_supported("-fno-rtti");
    build.flag_if_supported("-fno-strict-aliasing");

    // Prefer an MSVC-compatible compiler. Fall back gracefully.
    let compiler = env::var("NEX_NATIVE_CXX").ok();
    if let Some(c) = compiler {
        build.compiler(c);
    } else if let Ok(c) = env::var("CXX") {
        build.compiler(c);
    }
    // Target the host triple so clang++ emits MSVC-compatible objects.
    // `flag_if_supported` skips this under MSVC `cl`, which rejects `--target`.
    build.flag_if_supported("--target=x86_64-pc-windows-msvc");

    match build.try_compile("nex_native") {
        Ok(_) => {
            println!("cargo:rustc-cfg=has_native");
        }
        Err(err) => {
            // Graceful fallback: the crate exposes a pure-Rust implementation.
            println!("cargo:warning=failed to compile C++ hot path ({err}); falling back to Rust");
            println!("cargo:rustc-cfg=no_native");
        }
    }
}

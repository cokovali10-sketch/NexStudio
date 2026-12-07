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

    // Prefer an explicitly configured compiler. Fall back gracefully.
    let compiler = env::var("NEX_NATIVE_CXX")
        .ok()
        .or_else(|| env::var("CXX").ok());
    if let Some(c) = &compiler {
        build.compiler(c);
    }
    // clang on Windows needs the explicit MSVC target triple. Never pass this
    // to other hosts/compilers (on Linux it would try a cross-compile and fail).
    let target = env::var("TARGET").unwrap_or_default();
    if target.ends_with("pc-windows-msvc")
        && compiler
            .as_deref()
            .is_some_and(|c| c.to_ascii_lowercase().contains("clang"))
    {
        build.flag(format!("--target={target}"));
    }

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

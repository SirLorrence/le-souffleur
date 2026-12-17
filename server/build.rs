//! Build script workaround for espeak-rs-sys 0.1.9.
//!
//! The vendored espeak-ng inside espeak-rs-sys is configured by cmake, which
//! auto-detects a system `libsonic` (pulled in by speech-dispatcher/espeak-ng
//! packages) and compiles sonic calls into `wavegen.c`. The crate never emits
//! `cargo:rustc-link-lib=sonic`, so the final binary fails to link with
//! `undefined symbol: sonicCreateStream`. (On a machine without libsonic,
//! espeak-ng's cmake FetchContent-decodes sonic as an object library and it
//! links fine, which is why upstream never hit this.)
//!
//! This script links `sonic` (and `pcaudio`, if present) on unix when the
//! system libraries exist, matching what cmake detected.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        for lib in ["sonic", "pcaudio"] {
            if find_lib(lib) {
                println!("cargo:rustc-link-lib={}", lib);
            }
        }
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
fn find_lib(name: &str) -> bool {
    let prefix = format!("lib{}.", name);
    let dirs = [
        "/usr/lib",
        "/usr/lib64",
        "/usr/local/lib",
        "/usr/local/lib64",
        "/lib",
        "/lib64",
    ];
    dirs.iter().any(|dir| {
        std::fs::read_dir(dir)
            .map(|mut entries| {
                entries.any(|e| {
                    e.map(|e| e.file_name().to_string_lossy().starts_with(&prefix))
                        .unwrap_or(false)
                })
            })
            .unwrap_or(false)
    })
}
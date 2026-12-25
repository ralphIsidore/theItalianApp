//! Android only: copies the NDK's C++ runtime (libc++_shared.so) into the
//! folder `dx` packs into the APK. One of our dependencies (ONNX Runtime)
//! is C++ and needs it; Android doesn't provide it, and `dx` doesn't add it.
//! Without it the app crashes at launch with
//! `dlopen failed: library "libc++_shared.so" not found`.

use std::{env, fs, path::PathBuf};

fn main() {
    // Only matters when building for Android.
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("android") {
        return;
    }

    // Android's name for the CPU type, and the NDK's folder name for it.
    let arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
    let (abi, triple) = match arch.as_str() {
        "aarch64" => ("arm64-v8a", "aarch64-linux-android"), // real phones
        "x86_64" => ("x86_64", "x86_64-linux-android"),      // emulators
        "arm" => ("armeabi-v7a", "arm-linux-androideabi"),
        "x86" => ("x86", "i686-linux-android"),
        _ => return,
    };

    let Ok(ndk) = env::var("ANDROID_NDK_HOME") else {
        println!("cargo:warning=ANDROID_NDK_HOME isn't set, so libc++_shared.so wasn't copied");
        return;
    };

    // The NDK's tools folder is named after the computer you build on.
    // (It's darwin-x86_64 even on Apple Silicon Macs.)
    let host = if cfg!(target_os = "macos") {
        "darwin-x86_64"
    } else if cfg!(target_os = "windows") {
        "windows-x86_64"
    } else {
        "linux-x86_64"
    };

    let src = PathBuf::from(ndk)
        .join("toolchains/llvm/prebuilt")
        .join(host)
        .join("sysroot/usr/lib")
        .join(triple)
        .join("libc++_shared.so");

    // target/dx/<app>/<debug|release>/android/app/app/src/main/jniLibs/<abi>/
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let app = env::var("CARGO_PKG_NAME").unwrap();
    let profile = env::var("PROFILE").unwrap_or_else(|_| "debug".into());
    let dest_dir = manifest
        .join("target/dx")
        .join(&app)
        .join(&profile)
        .join("android/app/app/src/main/jniLibs")
        .join(abi);
    let dest = dest_dir.join("libc++_shared.so");

    // Re-run this script whenever the copy goes missing (e.g. after
    // `cargo clean`) or the NDK changes.
    println!("cargo:rerun-if-changed={}", dest.display());
    println!("cargo:rerun-if-env-changed=ANDROID_NDK_HOME");

    if let Err(e) = fs::create_dir_all(&dest_dir).and_then(|_| fs::copy(&src, &dest)) {
        println!(
            "cargo:warning=couldn't copy libc++_shared.so from {} to {}: {e}",
            src.display(),
            dest.display()
        );
    }
}
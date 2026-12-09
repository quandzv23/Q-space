# Q-space

Q-space is an Android game-space utility with game detection, floating controls,
per-game performance profiles, multitasking shortcuts and device telemetry.

The `rust-port` branch is the Rust migration track. The default `main` branch
remains unchanged while the native core and Android compatibility layer are
migrated and validated.

## Rust migration architecture

- **Rust workspace (`rust/`)**: root command execution, CPU/GPU telemetry,
  sysfs reads/writes, profile policy, frequency selection, write/read-back
  verification and safe package-process management.
- **JNI boundary (`RustBridge.kt`)**: a deliberately small adapter exposing
  Rust operations to Android components.
- **Android compatibility layer**: currently retains framework-bound Activity,
  foreground Service, overlay WindowManager, UsageStats, notification policy,
  Wi-Fi lock, telephony, media and package-manager integration. Those APIs are
  Android-owned and are being migrated behind thinner adapters.
- **Build**: Gradle invokes `cargo-ndk`; GitHub Actions tests the Rust crate and
  packages the Android APK for ARM64 and ARMv7.

## Rust core currently owns

- KernelSU root availability checks via `su`.
- CPU usage sampling from `/proc/stat`.
- GPU busy telemetry from `/sys/kernel/gpu/gpu_busy`.
- CPU/GPU performance, balanced and battery-saver profile policy.
- CPU available-frequency discovery and nearest-step selection.
- Sysfs writes with read-back verification and bounded retries.
- Background app cleanup with keyboard, active-game, Q-space and media-app
  exclusions.
- Process liveness checks and screen-off key event.

## Build requirements

- JDK 17
- Android SDK and NDK 26.3.11579264
- Rust stable with targets `aarch64-linux-android` and
  `armv7-linux-androideabi`
- `cargo-ndk`
- Gradle wrapper (already tracked in this repository)

Build and test:

```sh
cargo test --manifest-path rust/Cargo.toml
./gradlew assembleDebug
```

The Android Gradle `preBuild` task compiles the Rust shared library and places
it in `app/src/main/jniLibs` before APK packaging.

## Migration status

This is an incremental migration, not a claim that every UI class is Rust yet.
The existing Android screens and framework-bound services remain in place until
their replacements can preserve current behavior. The next migration stages
are: (1) move state/settings and game-selection policy into Rust, (2) replace
the Activity screen with a Rust UI, (3) move overlay presentation to a native
rendering surface while retaining the minimum WindowManager adapter, and
(4) reduce Android service classes to framework lifecycle/API glue.

Do not merge this branch into `main` until Rust tests, Android builds and
device-side regression tests pass on the Galaxy A21s / Atlas Kernel.

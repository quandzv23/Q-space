# Q-space

Q-space is an Android game-space utility with game detection, floating controls,
per-game performance profiles, multitasking shortcuts and device telemetry.

The \`rust-port\` branch is the Rust migration track. The default \`main\` branch
remains unchanged while the native core and Android compatibility layer are
migrated and validated.

## Rust migration architecture

- **Rust workspace (\`rust/\`)**: root command execution, CPU/GPU telemetry,
  sysfs reads/writes, profile policy, frequency selection, write/read-back
  verification and safe package-process management.
- **JNI boundary (\`RustBridge.kt\`)**: a deliberately small adapter exposing
  Rust operations to Android components.
- **Android compatibility layer**: currently retains framework-bound Activity,
  foreground Service, overlay WindowManager, UsageStats, notification policy,
  Wi-Fi lock, telephony, media and package-manager integration. Those APIs are
  Android-owned and are being migrated behind thinner adapters.
- **Build**: Gradle invokes \`cargo-ndk\`; GitHub Actions tests the Rust crate and
  packages the Android APK for ARM64 and ARMv7, plus a root permission module.

## Rust core currently owns

- KernelSU root availability checks, CPU/GPU telemetry, profile policy,
  frequency selection, sysfs writes with read-back verification and process
  management.
- The legacy SharedPreferences schema, typed read/write operations, quick-app
  and game-package sets, and intro-video history serialization.
- Selected-game state, installed-app search/sorting, and batched game-list
  membership decisions.
- Foreground game-session tracking, switching between selected games, and the
  call-block decision policy.
- Overlay state transitions (panel, DND, touch lock, call block, Wi-Fi
  optimization and selected profile).
- Edge-panel gesture decisions, drag bounds, overlay dimensions and DND filter
  selection.
- Intro-video selection, history updates and 0/90/180/270-degree rotation
  transitions. Android still grants the URI permission and renders thumbnails
  and playback.

## Root permission helper module

The GitHub Actions workflow builds a separate ZIP module alongside the APK.

- Module: \`qspace-permission-helper-module.zip\`
- **Author:** \`quandzvl25\` (recorded in \`module.prop\`)
- Root managers: Magisk, KernelSU and APatch
- Target package: \`com.quandzv23.gamespace\`
- Grants Usage Access and Display over other apps through AppOps, and attempts
  \`WRITE_SECURE_SETTINGS\` through \`pm grant\` where the ROM permits it.
- Does not automatically grant phone-state, call-answering or notification
  runtime permissions.
- Does not modify \`/system\`; install the ZIP through the root manager's module UI.
- If Q-space is already installed when the module is flashed, use the module's
  Action button or reboot. Otherwise, the boot service waits for Q-space to be
  installed and then applies the grants.

The module logs its result to
\`/data/adb/qspace-permission-helper.log\`.

## Build requirements

- JDK 17
- Android SDK and NDK 26.3.11579264
- Rust stable with targets \`aarch64-linux-android\` and
  \`armv7-linux-androideabi\`
- \`cargo-ndk\`
- Gradle wrapper (already tracked in this repository)

Build and test:

\`\`\`sh
cargo test --manifest-path rust/Cargo.toml
./gradlew assembleDebug
\`\`\`

The Android Gradle \`preBuild\` task compiles the Rust shared library and places
it in \`app/src/main/jniLibs\` before APK packaging.

## Migration status

The core policy and state layers have moved to Rust: settings/storage logic,
game-list selection, foreground-session tracking, overlay state, gesture
decisions, layout calculations and intro-video history/actions. The existing
Android Activity and overlay views are still Kotlin/XML, and Android framework
integrations remain in Kotlin where they depend on Activity, Service,
WindowManager, UsageStatsManager, PackageManager, NotificationManager,
TelephonyManager, Wi-Fi locks, wake locks, Photo Picker and Media3.

The remaining major stage is the presentation layer: replace the current
Activity/overlay rendering with a Rust UI while keeping a narrow Android host
for lifecycle and platform APIs. That stage must be validated separately
because changing the Activity/rendering backend affects media selection,
permissions, overlays and service interaction. This branch is not yet a
completed 100% Rust UI port.

Do not merge this branch into \`main\` until Rust tests, Android builds and
device-side regression tests pass on the Galaxy A21s / Atlas Kernel.

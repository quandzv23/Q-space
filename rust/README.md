# Q-space Rust core

This crate contains device policy and root-backed Android operations used by
Q-space.

## Modules

- `profiles.rs`: balanced / performance / battery-saver policy and captured defaults.
- `sysfs.rs`: KernelSU root shell, CPU/GPU telemetry, sysfs access, frequency
  lookup and write/read-back verification.
- `process.rs`: package validation, process checks and background cleanup.
- `settings.rs`: legacy preference keys, intro-video history serialization,
  selection and rotation transitions.
- `game_state.rs`: selected-game state.
- `app_picker.rs`: installed-app search/sort and batched game membership.
- `watcher.rs`: foreground-session tracker and call-block decision policy.
- `ui.rs`: overlay state reducer and DND filter policy.
- `gesture.rs`: edge-tab drag classification, clamping and release decisions.
- `layout.rs`: density/orientation calculations for overlay dimensions.
- `jni_api.rs`: JNI exports consumed by the Kotlin Android compatibility layer.

Profile identifiers passed over JNI are stable: 0 = Balanced, 1 = Performance,
2 = Battery Saver.

## Safety and device assumptions

The sysfs paths and target values preserve the existing Q-space A21s / Exynos
850 behavior. The Rust port does not invent new frequencies or change the
current GPU governor targets. Root commands are assembled from fixed paths and
fixed profile values; package names are validated before process commands.

Run the pure Rust unit tests with:

```sh
cargo test --manifest-path rust/Cargo.toml
```

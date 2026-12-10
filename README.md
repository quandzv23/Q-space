# Q-space

Q-space is an Android game-space utility with game detection, floating controls,
per-game performance profiles, multitasking shortcuts and device telemetry.

The rust-port branch is the Rust migration track. The default main branch
remains unchanged while the native core and Android compatibility layer are
migrated and validated.

## Root permission helper module

The GitHub Actions workflow builds a separate, manager-installable root
module ZIP alongside the Android APK.

- Module: qspace-permission-helper-module.zip
- Author shown in module metadata: **quandzvl25**
- Root managers: Magisk, KernelSU and APatch
- Target package: com.quandzv23.gamespace
- Grants only Usage Access, Display over other apps and WRITE_SECURE_SETTINGS
  where the Android build permits it.
- Does not grant call-state or notification permissions automatically.
- Does not modify /system; install the ZIP through the root manager's module UI.
- If the APK was already installed before flashing the module, use the module's
  Action button or reboot. Otherwise, the boot service waits for Q-space to be
  installed and then applies the grants.

The module logs its result to /data/adb/qspace-permission-helper.log.

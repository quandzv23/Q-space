# Q-space Permission Helper

**Author: quandzvl25**

This is a root-manager module for the Q-space Android app.

- Package: com.quandzv23.gamespace

## What it grants

Only the special access requested by Q-space:

1. GET_USAGE_STATS — Usage Access, required to detect the foreground game.
2. SYSTEM_ALERT_WINDOW — Display over other apps, required for the floating edge tab.
3. android.permission.WRITE_SECURE_SETTINGS — granted with pm grant when the Android build allows this development permission.

The module targets only the Q-space package. It does not change permissions for other apps or modify /system.

## Install

1. Install the Q-space APK.
2. Flash this ZIP from Magisk, KernelSU or APatch Manager.
3. Reboot. The boot service waits for Q-space to be installed and then applies the grants.
4. If Q-space was already installed and you do not want to reboot, open the module's Action button to apply the grants immediately.

The module does not need a custom recovery installer. Install it through the root manager.

## Permissions intentionally left to the user

The module does not grant READ_PHONE_STATE, ANSWER_PHONE_CALLS or POST_NOTIFICATIONS. These are optional/user-sensitive runtime permissions and should be requested by Android when the related feature is enabled.

Normal install-time permissions such as FOREGROUND_SERVICE, WAKE_LOCK and RECEIVE_BOOT_COMPLETED are handled by Android when Q-space is installed.

## Logs

Log file: /data/adb/qspace-permission-helper.log

If an OEM ROM rejects an operation, the reason is recorded there. Granting WRITE_SECURE_SETTINGS depends on the Android build's permission enforcement.

## Compatibility

The ZIP uses the common module layout (module.prop, service.sh, action.sh, customize.sh) supported by the Magisk, KernelSU and APatch managers. Install through the managers, not through custom recovery.

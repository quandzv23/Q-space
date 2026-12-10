#!/system/bin/sh
MODDIR="$(dirname "$0")"

. "$MODDIR/grant.sh"

# Wait until Android has finished booting and Package Manager is available.
while [ "$(getprop sys.boot_completed 2>/dev/null)" != "1" ]; do
    sleep 2
done

# The APK may be installed after the module. Keep a low-frequency check until
# the exact Q-space package appears; no permissions are granted to other apps.
while ! qspace_is_installed; do
    sleep 20
done

sleep 5
qspace_apply_permissions

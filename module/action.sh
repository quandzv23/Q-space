#!/system/bin/sh
MODDIR="$(dirname "$0")"

. "$MODDIR/grant.sh"
if qspace_apply_permissions; then
    echo "Q-space permissions applied. Log: $QSPACE_LOG"
else
    echo "Could not apply every permission. Check: $QSPACE_LOG"
fi

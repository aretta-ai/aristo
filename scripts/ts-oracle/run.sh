#!/bin/sh
set -eu
export ARISTO_NO_UPDATE_NOTIFIER=1
exec node "$(dirname "$0")/run.mjs" "$@"

#!/bin/sh
# The kjk program of the tests of the launcher's window. Each test starts it
# through a link in a folder of its own. The file `mode` in that folder says
# how the stand-in service behaves, and the service writes its log there. All
# tests share this file, because macOS checks each new program for seconds
# when many of them start at the same time.
here=$(dirname "$0")
tests=$(dirname "$(readlink "$0")")
if [ -f "$here/every_game" ]; then STUB_KJK_READY=1; export STUB_KJK_READY; fi
if [ "$1" = "installs" ]; then exec "$tests/stub_kjk.sh" "$@"; fi
if [ "$1" = "mod" ] && [ "$2" != "serve" ]; then
  STUB_MOD=$here
  export STUB_MOD
  exec "$tests/stub_mod.sh" "$@"
fi
case "$1" in
  "" | --*)
    # The game. It is open until the file `play.go` is there, or until the
    # test removes its folder.
    echo "$*" >> "$here/games"
    while [ -d "$here" ] && [ ! -f "$here/play.go" ]; do sleep 0.05; done
    exit 0 ;;
esac
STUB_SERVE_MODE=$(cat "$here/mode")
STUB_SERVE_LOG=$here/log
STUB_SERVE_RUNS=$here/runs
export STUB_SERVE_MODE STUB_SERVE_LOG STUB_SERVE_RUNS
exec "$tests/stub_serve.sh" "$@"

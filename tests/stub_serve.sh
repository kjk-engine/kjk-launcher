#!/bin/sh
# A stand-in for `kjk mod serve`, for the tests of the launcher's link to the
# mod service. It writes each line it receives into $STUB_SERVE_LOG, and one
# line per start into $STUB_SERVE_RUNS. STUB_SERVE_KJK is the kjk version in
# its hello (0.27.0 when unset). STUB_SERVE_MODE picks how it behaves:
#   ok          answers every request with fixed replies (the default)
#   change      as ok, and writes a change by "Claude Code" after the hello
#   old         is a kjk without `mod serve`: refuses the command, exit 2
#   newer       says hello with protocol 2
#   refuse      refuses the launcher's hello
#   crash       says hello, reads the launcher's hello and exits with 1
#   crash_once  crashes on its first start only, then acts as ok
# When its input ends, it writes "stopped" into the log and exits.
if [ "$1" != "mod" ] || [ "$2" != "serve" ]; then
  exit 2
fi
log=${STUB_SERVE_LOG:-/dev/null}
runs=${STUB_SERVE_RUNS:-/dev/null}
mode=${STUB_SERVE_MODE:-ok}
kjk=${STUB_SERVE_KJK:-0.27.0}
echo run >> "$runs"
if [ "$mode" = "crash_once" ]; then
  if [ "$(wc -l < "$runs")" -le 1 ]; then mode=crash; else mode=ok; fi
fi
if [ "$mode" = "old" ]; then
  echo "error: unrecognized subcommand 'serve'" >&2
  exit 2
fi
protocol=1
if [ "$mode" = "newer" ]; then protocol=2; fi
echo "{\"type\":\"hello\",\"protocol\":$protocol,\"kjk\":\"$kjk\",\"rev\":3,\"root\":\"/kjk\"}"

reply() {
  echo "{\"type\":\"reply\",\"id\":$1,\"ok\":true,\"result\":$2}"
}

while IFS= read -r line; do
  echo "$line" >> "$log"
  rest=${line#*\"id\":}
  id=${rest%%[!0-9]*}
  rest=${line#*\"op\":\"}
  op=${rest%%\"*}
  case "$mode:$op" in
    refuse:hello)
      echo "{\"type\":\"reply\",\"id\":$id,\"ok\":false,\"error_code\":\"PERSON_ONLY\",\"message\":\"kjk refuses the actor You for this action when an AI coding tool runs the command.\"}" ;;
    crash:hello)
      exit 1 ;;
    *:hello)
      reply "$id" '{"protocol":1,"person":true,"session":"serve-1"}'
      if [ "$mode" = "change" ]; then
        echo '{"type":"change","rev":4,"time":1,"actor":"Claude Code","ai":true,"profiles":["restored"],"untrusted_metadata":{"untrusted":true,"summary":"disable k1cp"}}'
      fi ;;
    *:status)
      reply "$id" '{"rev":3,"running":false,"games":[{"game":"k1","active":"restored","name":"Restored and fixed","health":{"state":"ready","problems":0,"warnings":2,"paused":[],"line":"Ready · 2 warnings"}},{"game":"tsl","active":"default-tsl","name":"Default","health":{"state":"ready","problems":0,"warnings":0,"paused":[],"line":"Ready"}}]}' ;;
    *:profiles)
      reply "$id" '[{"slug":"default-k1","name":"Default","game":"k1","active":false,"locked":false,"mods":0},{"slug":"restored","name":"Restored and fixed","game":"k1","active":true,"locked":false,"mods":12},{"slug":"default-tsl","name":"Default","game":"tsl","active":true,"locked":false,"mods":0}]' ;;
    *:access)
      reply "$id" '{"mode":"allow","paused":false}' ;;
    *:history)
      reply "$id" '[{"rev":3,"time":1,"actor":"Claude Code","ai":true,"untrusted_metadata":{"untrusted":true,"summary":"enable k1cp"}}]' ;;
    *:apply)
      reply "$id" '{"rev":4,"applies_on_next_start":false}' ;;
    *)
      echo "{\"type\":\"reply\",\"id\":$id,\"ok\":false,\"error_code\":\"BAD_REQUEST\",\"message\":\"$op is not a request\"}" ;;
  esac
done
echo stopped >> "$log"

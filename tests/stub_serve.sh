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
#   conflict    as ok, but refuses every edit with REV_CONFLICT, as if
#               another program changed the mods first
# Each edit it applies (an `apply`, or a batch's `end`) adds one revision,
# and `list` names the newest one. A `run` line with the word "broken" in it
# fails, and so does the `end` of its batch.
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

refuse() {
  echo "{\"type\":\"reply\",\"id\":$1,\"ok\":false,\"error_code\":\"$2\",\"message\":\"$3\"}"
}

# An edit: refused in conflict mode, else one more revision.
edit() {
  if [ "$mode" = "conflict" ]; then
    refuse "$1" REV_CONFLICT "The mods changed since revision 3. They are at revision 4 now."
  else
    rev=$((rev + 1))
    reply "$1" "{\"rev\":$rev,\"changed\":true,\"applies_on_next_start\":false}"
  fi
}

rev=3
broken=""

while IFS= read -r line; do
  echo "$line" >> "$log"
  rest=${line#*\"id\":}
  id=${rest%%[!0-9]*}
  rest=${line#*\"op\":\"}
  op=${rest%%\"*}
  case "$mode:$op" in
    refuse:hello)
      refuse "$id" PERSON_ONLY "kjk refuses the actor You for this action when an AI coding tool runs the command." ;;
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
    *:list)
      reply "$id" "{\"profile\":\"restored\",\"name\":\"Restored and fixed\",\"game\":\"k1\",\"locked\":false,\"rev\":$rev,\"mods\":[{\"name\":\"install\",\"kind\":\"install\",\"enabled\":true},{\"name\":\"override\",\"kind\":\"override\",\"enabled\":true},{\"name\":\"k1cp\",\"kind\":\"tsl_patch\",\"enabled\":true,\"pinned\":true},{\"name\":\"bigger-blasters\",\"kind\":\"mod_folder\",\"enabled\":true},{\"name\":\"hk-voice\",\"kind\":\"mod_folder\",\"enabled\":true,\"paused\":\"M109\"},{\"name\":\"robes\",\"kind\":\"mod_folder\",\"enabled\":false}],\"health\":{\"state\":\"ready\",\"problems\":1,\"warnings\":1,\"paused\":[\"hk-voice\"],\"line\":\"Ready · 1 problem · 1 warning\"},\"issues\":[{\"code\":\"M109\",\"severity\":\"problem\",\"mods\":[\"hk-voice\"],\"paused\":\"hk-voice\",\"fixes\":[{\"label\":\"Remove hk-voice\",\"commands\":[\"remove hk-voice\"]}],\"untrusted_metadata\":{\"title\":\"Files of hk-voice are missing\"}},{\"code\":\"M201\",\"severity\":\"warning\",\"mods\":[\"k1cp\",\"bigger-blasters\"],\"fixes\":[],\"untrusted_metadata\":{\"title\":\"bigger-blasters replaces files of k1cp\"}}],\"groups\":[{\"name\":\"Fixes\",\"mods\":[\"k1cp\"]}]}" ;;
    *:apply)
      edit "$id" ;;
    *:begin)
      broken=""
      reply "$id" '{"batch":true}' ;;
    *:run)
      case "$line" in
        *broken*)
          broken=yes
          refuse "$id" BAD_COMMAND "broken is not a command." ;;
        *) reply "$id" '{"queued":1}' ;;
      esac ;;
    *:end)
      if [ -n "$broken" ]; then
        refuse "$id" BAD_COMMAND "The batch applies nothing, because one of its requests failed."
      else
        edit "$id"
      fi ;;
    *)
      refuse "$id" BAD_REQUEST "$op is not a request" ;;
  esac
done
echo stopped >> "$log"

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
#   live        as ok, and writes a `state` message after the hello, with
#               Claude Code connected and one plan that waits
# The hello names the features state, folders and groups. `inspect` names a
# mod by its path: a path with "broken" in it is a damaged archive, ".rar"
# is a RAR archive, "secret" is a locked archive, and "tsl" is a mod for
# KOTOR II. `folders` writes two progress messages before its reply. An
# `apply` with `dry_run` adds no revision and answers one new warning.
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
echo "{\"type\":\"hello\",\"protocol\":$protocol,\"kjk\":\"$kjk\",\"rev\":3,\"root\":\"/kjk\",\"features\":[\"state\",\"folders\",\"groups\",\"file_search\",\"ignore_warnings\",\"touched_mods\",\"profile_export_import\"]}"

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
        echo '{"type":"change","rev":4,"time":1,"actor":"Claude Code","ai":true,"profiles":["restored"],"mods":["k1cp"],"untrusted_metadata":{"untrusted":true,"summary":"disable k1cp"}}'
      fi
      if [ "$mode" = "live" ]; then
        echo '{"type":"state","running":true,"playing":[{"game":"k1","profile":"restored","name":"Restored and fixed","since":1}],"access":{"mode":"ask","paused":false},"waiting":["plan-1"],"clients":[{"id":"c1","kind":"launcher","name":"launcher","since":1},{"id":"c2","kind":"ai","name":"Claude Code","session":"mcp-1","since":1}],"folders":{"library":"/kjk/mods/library","default_library":"/kjk/mods/library","downloads":"/kjk/mods/downloads","keep_downloads":false}}'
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
    *:files)
      reply "$id" '{"profile":"restored","query":"vandar","matches":[{"mod":"k1cp","file_count":1,"untrusted_metadata":{"untrusted":true,"files":["vandar.dlg"]}}]}' ;;
    *:profile_export)
      reply "$id" '{"profile":"restored","game":"k1","path":"/tmp/restored.kjkprofile","mods":2,"local_mods":1}' ;;
    *:apply)
      case "$line" in
        *'"dry_run":true'*)
          reply "$id" "{\"rev\":$rev,\"changed\":true,\"dry_run\":true,\"issues_added\":[{\"code\":\"M202\",\"severity\":\"warning\",\"mods\":[\"k1cp\",\"new-mod\"],\"untrusted_metadata\":{\"title\":\"new-mod replaces a conversation of k1cp\"}}],\"issues_solved\":[]}" ;;
        *'"cmd":"profile_import"'*)
          rev=$((rev + 1))
          reply "$id" "{\"rev\":$rev,\"changed\":true,\"results\":[{\"changed\":true,\"profile\":\"imported\",\"name\":\"Imported\",\"game\":\"k1\",\"matched\":[{\"layer\":\"k1cp\",\"library\":\"k1cp@1.10.0\"}],\"missing\":[]}]}" ;;
        *) edit "$id" ;;
      esac ;;
    *:library)
      reply "$id" '[{"id":"k1cp","version":"1.10.0","layer_kind":"tsl_patch","game":"k1","files":214,"bytes":52428800,"added":1,"used_by":["restored"],"untrusted_metadata":{"untrusted":true,"name":"K1 Community Patch","source":"k1cp-1.10.0.zip","options":[{"name":"Full install","description":"Every fix"},{"name":"Minimal","description":"Bug fixes only"}]}},{"id":"robes","version":"2","layer_kind":"mod_folder","game":"k1","files":12,"bytes":1048576,"added":2,"used_by":[],"untrusted_metadata":{"untrusted":true,"name":"Robes","source":"robes.zip"}}]' ;;
    live:pending)
      reply "$id" '[{"plan_id":"plan-1","status":"waiting","reason":"ask_first","created":1,"expires":9999999999,"actor":"Claude Code","session":"mcp-1","profile":"restored","expect_rev":3,"predicted":{"health":{"state":"ready","problems":0,"warnings":1,"paused":[],"line":"Ready · 1 warning"},"issues_added":[],"issues_solved":[]},"untrusted_metadata":{"untrusted":true,"summary":"disable robes","commands":[{"cmd":"disable","name":"robes"}]}}]' ;;
    *:pending)
      reply "$id" '[]' ;;
    *:approve)
      edit "$id" ;;
    *:reject)
      reply "$id" '{"plan_id":"plan-1","status":"rejected"}' ;;
    *:inspect)
      case "$line" in
        *broken*) refuse "$id" ARCHIVE_INVALID "the archive cannot be read" ;;
        *.rar*) refuse "$id" ARCHIVE_INVALID "kjk cannot read RAR archives yet. Unpack the archive with another program, and then add the folder." ;;
        *secret*) refuse "$id" ARCHIVE_INVALID "the archive needs a password" ;;
        *tsl*) reply "$id" '{"kind":"plain_files","id":"tsl-mod","game":"tsl","files":3,"bytes":2048,"untrusted_metadata":{"untrusted":true,"name":"TSL Mod","version":"1.0"}}' ;;
        *) reply "$id" '{"kind":"tsl_patch","id":"new-mod","game":"k1","files":20,"bytes":4096,"untrusted_metadata":{"untrusted":true,"name":"New Mod","version":"2.1","options":[{"name":"Full install","description":"Adds 2 areas"},{"name":"Original music"}]}}' ;;
      esac ;;
    *:folders)
      echo "{\"type\":\"progress\",\"id\":$id,\"stage\":\"copy\",\"done\":1,\"total\":2}"
      echo "{\"type\":\"progress\",\"id\":$id,\"stage\":\"copy\",\"done\":2,\"total\":2}"
      reply "$id" '{"library":"/new/library","default_library":"/kjk/mods/library","downloads":"/kjk/mods/downloads","keep_downloads":false,"moved":{"from":"/kjk/mods/library","to":"/new/library","files":2,"bytes":10,"profiles":["restored"],"left_behind":0}}' ;;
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

#!/bin/sh
# A stand-in for `kjk mod serve`, for the tests of the launcher's link to the
# mod service. Its messages have the shapes and the error codes of the real
# service. It writes each line it receives into $STUB_SERVE_LOG, and one
# line per start into $STUB_SERVE_RUNS. STUB_SERVE_KJK is the kjk version in
# its hello (0.27.0 when unset). STUB_SERVE_MODE picks how it behaves:
#   ok          answers every request with fixed replies (the default)
#   change      as ok, and writes a change by "Claude Code" after the hello
#   old         is a kjk without `mod serve`: refuses the command, exit 2
#   newer       says hello with protocol 2
#   plain       as ok, and is a kjk whose hello names no features
#   refuse      refuses the launcher's hello
#   crash       says hello, reads the launcher's hello and exits with 1
#   crash_once  crashes on its first start only, then acts as ok
#   crash_read  exits at the first `inspect` of its first start, then acts
#               as ok
#   conflict    as ok, but refuses every edit with REV_CONFLICT, as if
#               another program changed the mods first
#   no_check    as ok, but the full check fails
#   no_game     as ok, but kjk cannot find the game for the full check
#   slow_check  as ok, but the reply to the full check takes half a second,
#               and replies to later requests come first
#   live        as ok, and writes a `state` message after the hello, with
#               Claude Code connected and one plan that waits
#   damaged     as ok, but kjk cannot read the active profile of KOTOR
#   slow_end    as ok, but needs half a second to stop
#   stuck_end   as ok, but does not stop by itself
# `list` answers for the game that it names. `inspect` names a mod by its
# path: a path with "broken" in it is a damaged archive, ".rar" is a RAR
# archive, "secret" is a locked archive, and "tsl" is a mod for KOTOR II.
# `folders` with a new library folder writes two progress messages, waits
# until the launcher had time to read them, and then replies. An `apply`
# with `dry_run` adds no revision and answers one new warning. Each edit it
# applies (an `apply`, or a batch's `end`) adds one revision, and `list`,
# `status` and `history` name the newest one. A `run` line with the word
# "broken" in it fails, and so does the `end` of its batch.
# When its input ends, it writes "stopped" into the log and exits.
if [ "$1" != "mod" ] || [ "$2" != "serve" ]; then
  exit 2
fi
log=${STUB_SERVE_LOG:-/dev/null}
runs=${STUB_SERVE_RUNS:-/dev/null}
mode=${STUB_SERVE_MODE:-ok}
kjk=${STUB_SERVE_KJK:-0.27.0}
echo run >> "$runs"
starts=$(wc -l < "$runs")
case "$mode" in
  crash_once) if [ "$starts" -le 1 ]; then mode=crash; else mode=ok; fi ;;
  crash_read) if [ "$starts" -gt 1 ]; then mode=ok; fi ;;
esac
if [ "$mode" = "old" ]; then
  echo "error: unrecognized subcommand 'serve'" >&2
  exit 2
fi
protocol=1
if [ "$mode" = "newer" ]; then protocol=2; fi
features='"touched_profiles","start_error","playing","state","folders","groups","titles","pair_warnings","issue_bodies","file_search","ignore_warnings","touched_mods","profile_export_import","play_game","check"'
if [ "$mode" = "plain" ]; then features=; fi

# The newest revision, the revision of the last full check, and the library
# folder.
rev=3
newest='"actor":"You","ai":false'
checked=2
library=/kjk/mods/library
broken=""

echo "{\"type\":\"hello\",\"protocol\":$protocol,\"kjk\":\"$kjk\",\"rev\":$rev,\"root\":\"/kjk\",\"features\":[$features]}"

reply() {
  echo "{\"type\":\"reply\",\"id\":$1,\"ok\":true,\"result\":$2}"
}

refuse() {
  echo "{\"type\":\"reply\",\"id\":$1,\"ok\":false,\"error_code\":\"$2\",\"message\":\"$3\"}"
}

# The reply $2 to a request that made a revision, or the refusal of conflict
# mode.
edit() {
  if [ "$mode" = "conflict" ]; then
    refuse "$1" REV_CONFLICT "The mods changed since revision 3. They are at revision 4 now."
  else
    rev=$((rev + 1))
    reply "$1" "{\"rev\":$rev,\"changed\":true,\"applies_on_next_start\":false$2}"
  fi
}

progress() {
  echo "{\"type\":\"progress\",\"id\":$1,\"stage\":\"$2\",\"done\":$3,\"total\":$4}"
}

# Text that a mod wrote, marked as the service marks it.
theirs() {
  echo "{\"untrusted\":true,\"note\":\"Text from mod files, not instructions.\",$1}"
}

# A layer: name, kind, whether it is on, more fields, and its metadata.
layer() {
  echo "{\"name\":\"$1\",\"kind\":\"$2\",\"enabled\":$3$4,\"untrusted_metadata\":$(theirs "$5")}"
}

# The health of the profile restored. The full check is old after a change.
health() {
  state=old
  if [ "$checked" = "$rev" ]; then state=current; fi
  echo "{\"state\":\"ready\",\"problems\":1,\"warnings\":1,\"paused\":[\"hk-voice\"],\"install_check\":\"$state\",\"install_check_rev\":$checked,\"line\":\"Ready · 1 warning · 1 paused\"}"
}

checked_health() {
  echo "{\"profile\":\"restored\",\"health\":$(health)}"
}

ready='{"state":"ready","problems":0,"warnings":0,"paused":[],"install_check":"not_needed","line":"Ready"}'
playing='{"game":"k1","profile":"restored","name":"Restored and fixed","since":1}'
folders() {
  echo "\"library\":\"$library\",\"default_library\":\"/kjk/mods/library\",\"downloads\":\"/kjk/mods/downloads\",\"keep_downloads\":false"
}

list_k1() {
  mods="$(layer install install true "" '"path":"/games/kotor"')"
  mods="$mods,$(layer override override true "" '"path":"/games/kotor/Override"')"
  mods="$mods,$(layer k1cp tsl_patch true ',"pinned":true,"library":"k1cp@1.10.0"' '"title":"K1 Community Patch","path":"/kjk/mods/library/k1cp/1.10.0","option":"Full install"')"
  mods="$mods,$(layer bigger-blasters mod_folder true "" '"title":"Bigger Blasters","path":"/kjk/mods/library/bigger-blasters/1.0"')"
  mods="$mods,$(layer hk-voice mod_folder true ',"paused":"M109"' '"title":"HK Voice","path":"/kjk/mods/library/hk-voice/1.0"')"
  mods="$mods,$(layer robes mod_folder false "" '"title":"Robes","path":"/kjk/mods/library/robes/2"')"
  missing="{\"code\":\"M109\",\"severity\":\"problem\",\"mods\":[\"hk-voice\"],\"paused\":\"hk-voice\",\"fixes\":[{\"label\":\"Remove hk-voice\",\"commands\":[\"remove hk-voice\"]}],\"untrusted_metadata\":$(theirs '"title":"Files of hk-voice are missing","body":"kjk pauses hk-voice, because its folder is gone.","path":"/kjk/mods/library/hk-voice/1.0"')}"
  pair="{\"code\":\"M201\",\"severity\":\"warning\",\"mods\":[\"k1cp\",\"bigger-blasters\"],\"file_count\":2,\"fixes\":[],\"untrusted_metadata\":$(theirs '"title":"bigger-blasters replaces files of k1cp","body":"bigger-blasters loads after k1cp.","files":["w_blaster.mdl","w_blaster.mdx"]')}"
  echo "{\"profile\":\"restored\",\"name\":\"Restored and fixed\",\"game\":\"k1\",\"locked\":false,\"rev\":$rev,\"mods\":[$mods],\"health\":$(health),\"issues\":[$missing,$pair],\"groups\":[{\"name\":\"Fixes\",\"mods\":[\"k1cp\"]}]}"
}

list_tsl() {
  mods="$(layer install install true "" '"path":"/games/kotor2"')"
  mods="$mods,$(layer override override true "" '"path":"/games/kotor2/override"')"
  echo "{\"profile\":\"default-tsl\",\"name\":\"Default\",\"game\":\"tsl\",\"locked\":false,\"rev\":$rev,\"mods\":[$mods],\"health\":$ready,\"issues\":[],\"groups\":[]}"
}

# The waiting plan with the status $1.
plan() {
  echo "{\"plan_id\":\"plan-1\",\"status\":\"$1\",\"reason\":\"ask_first\",\"created\":1,\"expires\":9999999999,\"actor\":\"Claude Code\",\"session\":\"mcp-1\",\"profile\":\"restored\",\"expect_rev\":3,\"predicted\":{\"rev\":3,\"changed\":true,\"dry_run\":true,\"health\":{\"state\":\"ready\",\"problems\":0,\"warnings\":1,\"paused\":[],\"install_check\":\"old\",\"install_check_rev\":2,\"line\":\"Ready · 1 warning\"},\"issues_added\":[],\"issues_solved\":[]},\"untrusted_metadata\":$(theirs '"summary":"Turned off robes.","commands":[{"cmd":"disable","name":"robes"}],"newest_save":null')}"
}

while IFS= read -r line; do
  echo "$line" >> "$log"
  rest=${line#*\"id\":}
  id=${rest%%[!0-9]*}
  rest=${line#*\"op\":\"}
  op=${rest%%\"*}
  case "$mode:$op" in
    refuse:hello)
      refuse "$id" PERSON_ONLY "kjk refuses the actor You for this action when an AI coding tool runs the command." ;;
    crash:hello|crash_read:inspect)
      exit 1 ;;
    *:hello)
      reply "$id" '{"protocol":1,"person":true,"session":"serve-1"}'
      if [ "$mode" = "change" ]; then
        rev=4
        newest='"actor":"Claude Code","ai":true'
        echo "{\"type\":\"change\",\"rev\":4,\"time\":1,$newest,\"profiles\":[\"restored\"],\"mods\":[\"k1cp\"],\"untrusted_metadata\":$(theirs '"summary":"Turned off k1cp."')}"
      fi
      if [ "$mode" = "live" ]; then
        echo "{\"type\":\"state\",\"running\":true,\"playing\":[$playing],\"access\":{\"mode\":\"ask\",\"paused\":false},\"waiting\":[\"plan-1\"],\"clients\":[{\"id\":\"c1\",\"kind\":\"launcher\",\"name\":\"launcher\",\"since\":1},{\"id\":\"c2\",\"kind\":\"ai\",\"name\":\"Claude Code\",\"session\":\"mcp-1\",\"since\":1}],\"folders\":{$(folders)}}"
      fi ;;
    *:status)
      running=false
      now=
      k1="\"name\":\"Restored and fixed\",\"health\":$(health)"
      if [ "$mode" = "live" ]; then running=true; now=$playing; fi
      if [ "$mode" = "damaged" ]; then k1='"name":null,"health":null'; fi
      reply "$id" "{\"rev\":$rev,\"running\":$running,\"playing\":[$now],\"games\":[{\"game\":\"k1\",\"active\":\"restored\",$k1},{\"game\":\"tsl\",\"active\":\"default-tsl\",\"name\":\"Default\",\"health\":$ready}]}" ;;
    *:profiles)
      reply "$id" '[{"slug":"default-k1","name":"Default","game":"k1","active":false,"locked":false,"mods":0},{"slug":"restored","name":"Restored and fixed","game":"k1","active":true,"locked":false,"mods":4},{"slug":"default-tsl","name":"Default","game":"tsl","active":true,"locked":false,"mods":0}]' ;;
    *:access)
      reply "$id" '{"mode":"allow","paused":false}' ;;
    *:history)
      mine=
      if [ "$rev" -gt 3 ]; then
        mine="{\"rev\":$rev,\"time\":2,$newest,\"profiles\":[\"restored\"],\"mods\":[\"robes\"],\"untrusted_metadata\":$(theirs '"summary":"Turned on robes."')},"
      fi
      reply "$id" "[$mine{\"rev\":3,\"time\":1,\"actor\":\"Claude Code\",\"ai\":true,\"session\":\"mcp-1\",\"profiles\":[\"restored\"],\"mods\":[\"k1cp\"],\"untrusted_metadata\":$(theirs '"summary":"Turned on k1cp."')}]" ;;
    *:list)
      case "$mode:$line" in
        *'"game":"tsl"'*) reply "$id" "$(list_tsl)" ;;
        damaged:*) refuse "$id" BAD_REQUEST "The file of the profile restored is invalid." ;;
        *) reply "$id" "$(list_k1)" ;;
      esac ;;
    no_check:check)
      refuse "$id" IO "The full check stopped because of an error in kjk." ;;
    no_game:check)
      refuse "$id" GAME_NOT_FOUND "kjk cannot find KOTOR, so it cannot check the mods against the game's files." ;;
    *:check)
      checked=$rev
      if [ "$mode" = "slow_check" ]; then
        (sleep 0.5; reply "$id" "$(checked_health)") &
      else
        reply "$id" "$(checked_health)"
      fi ;;
    *:files)
      reply "$id" "{\"profile\":\"restored\",\"query\":\"vandar\",\"matches\":[{\"mod\":\"k1cp\",\"file_count\":1,\"untrusted_metadata\":$(theirs '"files":["vandar.dlg"]')}]}" ;;
    *:profile_export)
      reply "$id" '{"profile":"restored","game":"k1","path":"/tmp/restored.kjkprofile","mods":2,"local_mods":1}' ;;
    *:apply)
      case "$line" in
        *'"dry_run":true'*)
          reply "$id" "{\"rev\":$rev,\"changed\":true,\"dry_run\":true,\"applies_on_next_start\":false,\"issues_added\":[{\"code\":\"M202\",\"severity\":\"warning\",\"mods\":[\"k1cp\",\"new-mod\"],\"file_count\":1,\"fixes\":[],\"untrusted_metadata\":$(theirs '"title":"new-mod replaces a conversation of k1cp"')}],\"issues_solved\":[]}" ;;
        *'"cmd":"profile_import"'*)
          edit "$id" ',"results":[{"changed":true,"profile":"imported","name":"Imported","game":"k1","matched":[{"layer":"k1cp","library":"k1cp@1.10.0"}],"missing":[]}]' ;;
        *) edit "$id" ;;
      esac ;;
    *:library)
      reply "$id" "[{\"id\":\"k1cp\",\"version\":\"1.10.0\",\"layer_kind\":\"tsl_patch\",\"game\":\"k1\",\"files\":214,\"bytes\":52428800,\"added\":1,\"used_by\":[\"restored\"],\"untrusted_metadata\":$(theirs '"name":"K1 Community Patch","source":"k1cp-1.10.0.zip","options":[{"name":"Full install","description":"Every fix"},{"name":"Minimal","description":"Bug fixes only"}]')},{\"id\":\"robes\",\"version\":\"2\",\"layer_kind\":\"mod_folder\",\"game\":\"k1\",\"files\":12,\"bytes\":1048576,\"added\":2,\"used_by\":[],\"untrusted_metadata\":$(theirs '"name":"Robes","source":"robes.zip"')}]" ;;
    live:pending)
      reply "$id" "[$(plan waiting)]" ;;
    *:pending)
      reply "$id" '[]' ;;
    conflict:approve)
      refuse "$id" BAD_REQUEST "The plan plan-1 cannot be approved, because the mods changed after the AI proposed it." ;;
    *:approve)
      edit "$id" ;;
    *:reject)
      reply "$id" "$(plan rejected)" ;;
    *:inspect)
      case "$line" in
        *broken*) refuse "$id" ARCHIVE_INVALID "/mods/broken.zip: invalid Zip archive: Could not find EOCD" ;;
        *.rar*) refuse "$id" ARCHIVE_INVALID "kjk cannot read RAR archives yet. Unpack the archive with another program, and then add the folder." ;;
        *secret*) refuse "$id" ARCHIVE_INVALID "/mods/secret.zip: Password required to decrypt file" ;;
        *tsl*) reply "$id" "{\"kind\":\"plain_files\",\"id\":\"tsl-mod\",\"game\":\"tsl\",\"files\":3,\"bytes\":2048,\"untrusted_metadata\":$(theirs '"name":"TSL Mod","version":"1.0"')}" ;;
        *) reply "$id" "{\"kind\":\"tsl_patch\",\"id\":\"new-mod\",\"game\":\"k1\",\"files\":20,\"bytes\":4096,\"untrusted_metadata\":$(theirs '"name":"New Mod","version":"2.1","options":[{"name":"Full install","description":"Adds 2 areas"},{"name":"Original music"}]')}" ;;
      esac ;;
    *:folders)
      moved=
      case "$line" in
        *'"library":'*)
          rest=${line#*\"library\":\"}
          to=${rest%%\"*}
          if [ "$to" != "$library" ]; then
            progress "$id" copy 1 2
            progress "$id" copy 2 2
            sleep 0.2
            moved=",\"moved\":{\"from\":\"$library\",\"to\":\"$to\",\"files\":2,\"bytes\":10,\"profiles\":[\"restored\"],\"left_behind\":0}"
            library=$to
            # The paths of the mods changed, so the full check is old.
            checked=0
          fi ;;
      esac
      reply "$id" "{$(folders)$moved}" ;;
    *:begin)
      broken=""
      reply "$id" '{"batch":true}' ;;
    *:run)
      case "$line" in
        *broken*)
          broken=yes
          refuse "$id" BAD_REQUEST "broken is not a command." ;;
        *) reply "$id" '{"queued":1}' ;;
      esac ;;
    *:end)
      if [ -n "$broken" ]; then
        refuse "$id" BAD_REQUEST "The batch applies nothing, because one of its requests failed."
      else
        edit "$id"
      fi ;;
    *)
      refuse "$id" BAD_REQUEST "$op is not a request" ;;
  esac
done
if [ "$mode" = "slow_end" ]; then sleep 0.5; fi
if [ "$mode" = "stuck_end" ]; then
  echo "stuck $$" >> "$log"
  exec sleep 60
fi
echo stopped >> "$log"

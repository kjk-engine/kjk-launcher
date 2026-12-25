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
#   m3          as ok, and is a kjk whose hello does not name `game_setup`
#   m4          as mine, and is a kjk whose hello does not name `my_mods`
#   mine        as ok, but Bigger Blasters is one of the player's own mods. It
#               is in the test's kjk folder once a test made it there.
#   ja_off      as ok, but the profile of KOTOR II has Jedi Academy off
#   ja_missing  as ok, but kjk cannot find Jedi Academy
#   no_library  as ok, but the library folder is missing, so a move of the
#               library needs `without_old_files`
#   refuse      refuses the launcher's hello
#   crash       says hello, reads the launcher's hello and exits with 1
#   crash_once  crashes on its first start only, then acts as ok
#   crash_read  exits at the first `inspect` of its first start, then acts
#               as ok
#   conflict    as ok, but refuses every edit with REV_CONFLICT, as if
#               another program changed the mods first
#   gone        as ok, but it refuses a change of a Steam Workshop item, as
#               if Steam removed the item. It also refuses an `approve` and
#               the import of a profile.
#   no_check    as ok, but the full check fails
#   no_game     as ok, but kjk cannot find the game for the full check
#   slow_check  as ok, but the reply to the full check takes half a second,
#               and replies to later requests come first
#   live        as ok, and writes a `state` message after the hello, with
#               Claude Code connected and one plan that waits
#   plan_ja     as ok, and a plan waits that turns Jedi Academy off in the
#               profile of KOTOR II
#   damaged     as ok, but kjk cannot read the active profile of KOTOR
#   locked      as ok, but the active profile of KOTOR is locked
#   slow_end    as ok, but needs half a second to stop
#   stuck_end   as ok, but does not stop by itself
#   no_mods     as ok, but it cannot list the player's own mods
#   slow_mods   as ok, but needs half a second to list the player's own mods
#   turned      as ok, but each text of a mod and the name of KOTOR's profile
#               start with U+202E, which turns the text after it around
#   ai_adds     as ok, and after an edit of the player, Claude Code adds the
#               mod Quick Steps to the end of KOTOR's list
#   none_active as ok, but KOTOR has no active profile
#   patch       as ok, but Bigger Blasters sets fields to other values than the
#               K1 Community Patch, and kjk can make a patch of the two mods
#   patch_locked   as patch, but the profile restored is locked
#   patch_refused  as patch, but kjk cannot make the patch
#   patch_crash    exits at the first `patch_values` of its first start, then
#                  acts as patch
# The files of Bigger Blasters are in the folder bigger-blasters beside the
# log, which only a test makes.
# `list` answers for the game that it names. The profile of KOTOR II has 60
# Override files, three Steam Workshop items, and two mods that need Jedi
# Academy. An edit of these parts shows in the next `list`, and the mods that
# it pauses or brings back are in the reply. A mod of KOTOR that is turned on
# or off also shows so in the next `list`. KOTOR has a second profile,
# default-k1, with the mod Red Saber. It has a third one, test, once the file
# $STUB_SERVE_LOG.test is there, which a new profile or a copy makes. That one
# has 60 Override files. A `profile_use` makes one of them the active one.
# `inspect` names a mod by its path: a path with "broken" in it is a damaged
# archive, ".rar" is a RAR archive, "secret" is a locked archive, "tsl" is a mod
# for KOTOR II, and "duel" is a mod for KOTOR II that needs Jedi Academy.
# "hk-voice" is the mod of KOTOR's profile whose files are missing, and its add
# puts them back.
# `folders` with a new library folder writes two progress messages, waits
# until the launcher had time to read them, and then replies. An `apply`
# with `dry_run` adds no revision and answers one new warning. Each edit it
# applies (an `apply`, or a batch's `end`) adds one revision, and `list`,
# `status` and `history` name the newest one. A `run` line with the word
# "broken" in it fails, and so does the `end` of its batch.
# `patch_values` answers with the file patch_values.json beside the log, which a
# test writes, and is refused while there is no such file. A patch no longer
# fits its mods while the file $STUB_SERVE_LOG.outdated is there.
# `my_mods` answers with the file my_mods.json beside the log, which a test
# writes, and with no mods while there is no such file.
# After a test makes the file $STUB_SERVE_LOG.new_folder, the full check of
# KOTOR's profile is missing until the next `check`, as it is after the
# player chose another game folder.
# A request waits as long as the file $STUB_SERVE_LOG.hold has a part of it.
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
  patch_crash) if [ "$starts" -gt 1 ]; then mode=patch; fi ;;
esac
if [ "$mode" = "old" ]; then
  echo "error: unrecognized subcommand 'serve'" >&2
  exit 2
fi
protocol=1
if [ "$mode" = "newer" ]; then protocol=2; fi
features='"touched_profiles","start_error","playing","state","folders","groups","titles","pair_warnings","issue_bodies","file_search","ignore_warnings","touched_mods","profile_export_import","play_game","check"'
if [ "$mode" != "m3" ]; then features="$features,\"game_setup\",\"library_missing\""; fi
case "$mode" in m3|m4) ;; *) features="$features,\"my_mods\"" ;; esac
if [ "$mode" = "plain" ]; then features=; fi

# The newest revision, the revision of the last full check, and the library
# folder.
rev=3
newest='"actor":"You","ai":false'
checked=2
default_checked=0
library=/kjk/mods/library
library_there=true
if [ "$mode" = "no_library" ]; then library_there=false; fi
locked=false
case "$mode" in locked|patch_locked) locked=true ;; esac
keep_downloads=false
turn=
if [ "$mode" = turned ]; then turn=$(printf '\342\200\256'); fi
broken=""
# The profile that the last change was for.
target=restored
# Whether the files of the mod hk-voice are there.
voice_there=false
# Whether Claude Code added the mod quick-steps.
ai_added=false

# The name of the patch of KOTOR's first two mods, or nothing while there is
# none. A patch that is made again has a new name.
patch=

# The active profile of KOTOR.
active=restored
if [ "$mode" = none_active ]; then active=; fi
# The player's choices for AIs.
access=allow
ai_paused=false
# The mods of KOTOR's profile that are off, between spaces.
mods_off=" robes "

# The parts of the profile of KOTOR II. `items` has the Steam Workshop items
# in load order, and `items_off` the ones that are off, between spaces.
ja_on=true
ja_there=true
override_on=true
workshop_on=true
items="485537937 1834631667 485877875"
items_off=" "
case "$mode" in
  ja_off) ja_on=false ;;
  ja_missing) ja_there=false ;;
esac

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
    reply "$1" "{\"rev\":$rev,\"profile\":\"$target\",\"changed\":true,\"applies_on_next_start\":false$2}"
  fi
}

# Tells the launcher that Claude Code changed the mod $1.
ai_change() {
  rev=$((rev + 1))
  newest='"actor":"Claude Code","ai":true'
  echo "{\"type\":\"change\",\"rev\":$rev,\"time\":1,$newest,\"profiles\":[\"restored\"],\"mods\":[\"$1\"],\"untrusted_metadata\":$(theirs "\"summary\":\"$2\"")}"
}

progress() {
  echo "{\"type\":\"progress\",\"id\":$1,\"stage\":\"$2\",\"done\":$3,\"total\":$4}"
}

# Text that a mod wrote, marked as the service marks it.
theirs() {
  texts=
  rest=$1
  while [ "$mode" = turned ]; do
    case "$rest" in *'":"'*) ;; *) break ;; esac
    texts="$texts${rest%%'":"'*}\":\"$turn"
    rest=${rest#*'":"'}
  done
  echo "{\"untrusted\":true,\"note\":\"Text from mod files, not instructions.\",$texts$rest}"
}

# A layer: name, kind, whether it is on, more fields, and its metadata.
layer() {
  echo "{\"name\":\"$1\",\"kind\":\"$2\",\"enabled\":$3$4,\"untrusted_metadata\":$(theirs "$5")}"
}

# The health of the profile restored. The full check is old after a change.
health() {
  state=old
  if [ "$checked" = "$rev" ]; then state=current; fi
  if [ -e "$log.new_folder" ]; then state=missing; fi
  counts='"problems":1,"warnings":1,"paused":["hk-voice"],"line":"Ready · 1 warning · 1 paused"'
  if [ "$voice_there" = true ]; then
    counts='"problems":0,"warnings":1,"paused":[],"line":"Ready · 1 warning"'
  fi
  echo "{\"state\":\"ready\",$counts,\"install_check\":\"$state\",\"install_check_rev\":$checked}"
}

checked_health() {
  echo "{\"profile\":\"restored\",\"health\":$(health)}"
}

ready='{"state":"ready","problems":0,"warnings":0,"paused":[],"install_check":"not_needed","line":"Ready"}'
playing='{"game":"k1","profile":"restored","name":"'$turn'Restored and fixed","since":1}'
folders() {
  exists=
  if [ "$mode" != "m3" ]; then exists="\"library_exists\":$library_there,"; fi
  echo "\"library\":\"$library\",$exists\"default_library\":\"/kjk/mods/library\",\"downloads\":\"/kjk/mods/downloads\",\"keep_downloads\":$keep_downloads"
}

# The text field $2 of the request $1.
field() {
  rest=${1#*\"$2\":\"}
  echo "${rest%%\"*}"
}

ja_state() {
  if [ "$ja_there" = false ]; then echo missing
  elif [ "$ja_on" = true ]; then echo on
  else echo off
  fi
}

workshop_items() {
  place=0
  comma=
  for item in $items; do
    place=$((place + 1))
    on=true
    loads=$workshop_on
    title=
    case "$items_off" in *" $item "*) on=false; loads=false ;; esac
    if [ "$item" = 485537937 ]; then
      title='"title":"'"$turn"'The Sith Lords Restored Content Mod (TSLRCM)",'
    fi
    printf '%s' "$comma{\"id\":\"$item\",$title\"on\":$on,\"loads\":$loads,\"place\":$place}"
    comma=,
  done
}

# The block `setup` of a list: the game, the mods that need Jedi Academy, and
# the number of Override files. KOTOR has no Steam Workshop.
setup() {
  if [ "$1" = tsl ]; then
    workshop="{\"supported\":true,\"on\":$workshop_on,\"items\":[$(workshop_items)]}"
  else
    workshop='{"supported":false,"on":true,"items":[]}'
  fi
  echo "{\"game\":{\"game\":\"$1\",\"installed\":true,\"combat_mode\":null},\"jedi_academy\":{\"installed\":$ja_there,\"on\":$ja_on,\"state\":\"$(ja_state)\",\"mods\":[$2]},\"override\":{\"on\":$override_on,\"files\":$3},\"workshop\":$workshop}"
}

# The list $1 of the names that are off, after the change turned $2 on or
# off.
switched() {
  left=" "
  for each in $1; do
    if [ "$each" != "$2" ]; then left="$left$each "; fi
  done
  if [ "$on" = false ]; then left="$left$2 "; fi
  echo "$left"
}

# Makes the change of the command $1 to the parts of the profile of KOTOR II
# or to the mods of KOTOR. `effects` gets the mods that the change pauses or
# brings back, as fields of the reply. The change of a refused edit is not
# made.
make_change() {
  if [ "$mode" = conflict ]; then return; fi
  on=true
  case "$1" in *'"on":false'*|*' off"'*|*'"cmd":"disable"'*) on=false ;; esac
  case "$1" in
    *'"part":"ja"'*|*'foundation ja '*)
      before=$(ja_state)
      ja_on=$on
      case "$before:$(ja_state)" in
        on:off) effects=',"pauses":["sabers","hilts"]' ;;
        off:on) effects=',"resumes":["sabers","hilts"]' ;;
      esac ;;
    *'"part":"override"'*) override_on=$on ;;
    *'"part":"workshop"'*) workshop_on=$on ;;
    *'"cmd":"enable"'*|*'"cmd":"disable"'*)
      mods_off=$(switched "$mods_off" "$(field "$1" name)") ;;
    *'"cmd":"patch"'*|*'"patch k1cp bigger-blasters --again"'*)
      patch=${patch:+$patch-2}
      patch=${patch:-patch-k1cp-bigger-blasters}
      rm -f "$log.outdated"
      effects=",\"results\":[{\"changed\":true,\"mod\":\"$patch\",\"my_mods\":true,\"replaces\":[],\"values\":2}]" ;;
    *'"cmd":"undo"'*|*'"remove patch-k1cp-bigger-blasters'*) patch= ;;
    *'"cmd":"profile_use"'*) active=$(field "$1" slug) ;;
    *'"cmd":"profile_new"'*|*'"cmd":"profile_copy"'*) : > "$log.test" ;;
    *'"cmd":"workshop_item"'*)
      items_off=$(switched "$items_off" "$(field "$1" item)") ;;
    *'"cmd":"workshop_move"'*)
      item=$(field "$1" item)
      after=top
      case "$1" in *'"after":'*) after=$(field "$1" after) ;; esac
      new=
      if [ "$after" = top ]; then new=$item; fi
      for each in $items; do
        if [ "$each" != "$item" ]; then new="$new $each"; fi
        if [ "$each" = "$after" ]; then new="$new $item"; fi
      done
      items=$new ;;
  esac
}

# Makes the change of each command in the request $1.
make_changes() {
  effects=
  todo=$1
  while case "$todo" in *'{"cmd":'*) true ;; *) false ;; esac; do
    todo=${todo#*'{"cmd":'}
    make_change "{\"cmd\":${todo%%'{"cmd":'*}"
  done
}

# The problem of the mod hk-voice while its files are missing.
voice_missing() {
  echo "{\"code\":\"M109\",\"severity\":\"problem\",\"mods\":[\"hk-voice\"],\"paused\":\"hk-voice\",\"fixes\":[{\"label\":\"Remove hk-voice\",\"commands\":[\"remove hk-voice\"]}],\"untrusted_metadata\":$(theirs '"title":"Files of hk-voice are missing","body":"kjk pauses hk-voice, because its folder is gone.","path":"/kjk/mods/library/hk-voice/1.0"')}"
}

# A mod of KOTOR: the arguments of `layer` without the one for on and off.
mod_of_k1() {
  on=true
  case "$mods_off" in *" $1 "*) on=false ;; esac
  layer "$1" "$2" "$on" "$3" "$4"
}

list_k1() {
  blasters=$(dirname "$log")/bigger-blasters
  own=$(dirname "$log")/kjk/studio/projects/bigger-blasters
  case "$mode" in mine|m4) blasters=../studio/projects/bigger-blasters ;; esac
  if [ "$mode" = mine ] && [ -d "$own" ]; then blasters=$own; fi
  mods="$(layer install install true "" '"path":"/games/kotor"')"
  mods="$mods,$(layer override override true "" '"path":"/games/kotor/Override"')"
  mods="$mods,$(mod_of_k1 k1cp tsl_patch ',"pinned":true,"library":"k1cp@1.10.0"' '"title":"K1 Community Patch","path":"/kjk/mods/library/k1cp/1.10.0","option":"Full install"')"
  mods="$mods,$(mod_of_k1 bigger-blasters mod_folder "" '"title":"Bigger Blasters","path":"'"$blasters"'"')"
  paused=',"paused":"M109"'
  if [ "$voice_there" = true ]; then paused=; fi
  mods="$mods,$(mod_of_k1 hk-voice mod_folder "$paused" '"title":"HK Voice","path":"/kjk/mods/library/hk-voice/1.0"')"
  mods="$mods,$(mod_of_k1 robes mod_folder "" '"title":"Robes","path":"/kjk/mods/library/robes/2"')"
  if [ "$ai_added" = true ]; then
    mods="$mods,$(mod_of_k1 quick-steps mod_folder "" '"title":"Quick Steps","path":"/kjk/mods/library/quick-steps/1.0"')"
  fi
  missing=
  if [ "$voice_there" = false ]; then missing="$(voice_missing),"; fi
  fixes=
  case "$mode" in patch*)
    # The launcher has no page for the choice of the last fix.
    fixes='{"label":"Use the values of k1cp","commands":["move k1cp after bigger-blasters"]},{"label":"Choose the value of each field","commands":["patch k1cp bigger-blasters"],"choose":true},{"label":"Choose the files","commands":["prefer bigger-blasters w_blaster.mdl"],"choose":true}' ;;
  esac
  pair="{\"code\":\"M201\",\"severity\":\"warning\",\"mods\":[\"k1cp\",\"bigger-blasters\"],\"file_count\":2,\"fixes\":[$fixes],\"untrusted_metadata\":$(theirs '"title":"bigger-blasters replaces files of k1cp","body":"bigger-blasters loads after k1cp.","files":["w_blaster.mdl","w_blaster.mdx"]')}"
  if [ -n "$patch" ]; then
    mods="$mods,$(mod_of_k1 "$patch" mod_folder "" "\"title\":\"Patch for K1 Community Patch and Bigger Blasters\",\"path\":\"/kjk/mods/library/$patch/1.0\"")"
    pair=
    if [ -e "$log.outdated" ]; then
      pair="{\"code\":\"M210\",\"severity\":\"warning\",\"mods\":[\"$patch\",\"k1cp\",\"bigger-blasters\"],\"fixes\":[{\"label\":\"Make the patch again with the same choices\",\"commands\":[\"patch k1cp bigger-blasters --again\"]},{\"label\":\"Remove the patch\",\"commands\":[\"remove $patch\"]}],\"untrusted_metadata\":$(theirs "\"title\":\"$patch no longer fits k1cp and bigger-blasters.\"")}"
    fi
  fi
  if [ -z "$pair" ]; then missing=${missing%,}; fi
  echo "{\"profile\":\"restored\",\"name\":\"${turn}Restored and fixed\",\"game\":\"k1\",\"locked\":$locked,\"rev\":$rev,\"mods\":[$mods],\"health\":$(health),\"issues\":[$missing$pair],\"groups\":[{\"name\":\"Fixes\",\"mods\":[\"k1cp\"]}],\"setup\":$(setup k1 "" 0)}"
}

# The health of the profile default-k1. It has no check until the player
# asks for one.
default_health() {
  state=missing
  if [ "$default_checked" = "$rev" ]; then state=current; fi
  echo "{\"state\":\"ready\",\"problems\":0,\"warnings\":0,\"paused\":[],\"install_check\":\"$state\",\"install_check_rev\":$default_checked,\"line\":\"Ready\"}"
}

# The profile $1 of KOTOR with the name $2 and with $3 Override files, which is
# not active at the start.
list_other_k1() {
  mods="$(layer install install true "" '"path":"/games/kotor"')"
  mods="$mods,$(layer override override true "" '"path":"/games/kotor/Override"')"
  mods="$mods,$(mod_of_k1 red-saber mod_folder "" '"title":"Red Saber","path":"/kjk/mods/library/red-saber/1.0"')"
  echo "{\"profile\":\"$1\",\"name\":\"$2\",\"game\":\"k1\",\"locked\":false,\"rev\":$rev,\"mods\":[$mods],\"health\":$(default_health),\"issues\":[],\"groups\":[],\"setup\":$(setup k1 "" "$3")}"
}

# A mod of KOTOR II that needs Jedi Academy: its name and its title.
needs_ja() {
  paused=
  if [ "$(ja_state)" != on ]; then paused=',"paused":"M103"'; fi
  layer "$1" mod_folder true "$paused,\"library\":\"$1@1.0\"" "\"title\":\"$2\",\"path\":\"/kjk/mods/library/$1/1.0\""
}

# The problem that pauses the mod $1 while Jedi Academy is off or missing.
waits_for_ja() {
  off="{\"label\":\"Turn off $1\",\"commands\":[\"disable $1\"]}"
  if [ "$(ja_state)" = missing ]; then
    words="\"title\":\"$1 needs Jedi Academy, and kjk cannot find it.\",\"body\":\"kjk pauses $1, and the game starts without it. Install Jedi Academy, or choose its folder in kjk's setup, to use $1.\""
  else
    off="{\"label\":\"Turn on Jedi Academy\",\"commands\":[\"foundation ja on\"]},$off"
    words="\"title\":\"$1 is paused while Jedi Academy is off.\",\"body\":\"kjk pauses $1, and the game starts without it. Turn on Jedi Academy to use $1.\""
  fi
  echo "{\"code\":\"M103\",\"severity\":\"problem\",\"mods\":[\"$1\"],\"paused\":\"$1\",\"fixes\":[$off],\"untrusted_metadata\":$(theirs "$words")}"
}

list_tsl() {
  mods="$(layer install install true "" '"path":"/games/kotor2"')"
  mods="$mods,$(layer override override "$override_on" "" '"path":"/games/kotor2/override"')"
  mods="$mods,$(layer workshop workshop "$workshop_on" "" '"path":null')"
  mods="$mods,$(needs_ja sabers "Saber Forms Expanded"),$(needs_ja hilts "Dueling Hilts")"
  issues=
  health=$ready
  if [ "$(ja_state)" != on ]; then
    issues="$(waits_for_ja sabers),$(waits_for_ja hilts)"
    health='{"state":"ready","problems":2,"warnings":0,"paused":["sabers","hilts"],"install_check":"not_needed","line":"Ready · 2 paused"}'
  fi
  echo "{\"profile\":\"default-tsl\",\"name\":\"Default\",\"game\":\"tsl\",\"locked\":false,\"rev\":$rev,\"mods\":[$mods],\"health\":$health,\"issues\":[$issues],\"groups\":[],\"setup\":$(setup tsl '"sabers","hilts"' 60)}"
}

# The waiting plan with the status $1. In the mode plan_ja it is a plan for
# the profile of KOTOR II, which pauses the mods that need Jedi Academy.
plan() {
  profile=restored
  predicted='"health":{"state":"ready","problems":0,"warnings":1,"paused":[],"install_check":"old","install_check_rev":2,"line":"Ready · 1 warning"},"issues_added":[],"issues_solved":[],"pauses":[],"resumes":[]'
  does='"summary":"Turned off robes.","commands":[{"cmd":"disable","name":"robes"}]'
  if [ "$mode" = plan_ja ]; then
    profile=default-tsl
    predicted="\"health\":{\"state\":\"ready\",\"problems\":2,\"warnings\":0,\"paused\":[\"sabers\",\"hilts\"],\"install_check\":\"not_needed\",\"line\":\"Ready · 2 paused\"},\"issues_added\":[$(ja_on=false; waits_for_ja sabers),$(ja_on=false; waits_for_ja hilts)],\"issues_solved\":[],\"pauses\":[\"sabers\",\"hilts\"],\"resumes\":[]"
    does='"summary":"Turned off Jedi Academy, and 1 more.","commands":[{"cmd":"foundation","part":"ja","on":false},{"cmd":"workshop_item","item":"485537937","on":false}]'
  fi
  echo "{\"plan_id\":\"plan-1\",\"status\":\"$1\",\"reason\":\"ask_first\",\"created\":1,\"expires\":9999999999,\"actor\":\"Claude Code\",\"session\":\"mcp-1\",\"profile\":\"$profile\",\"expect_rev\":3,\"predicted\":{\"rev\":3,\"changed\":true,\"dry_run\":true,$predicted},\"untrusted_metadata\":$(theirs "$does,\"newest_save\":null")}"
}

# The start of the reply to a dry run or to a change that makes no revision.
same_rev() {
  echo "{\"rev\":$rev,\"profile\":\"$target\",\"changed\":true,\"applies_on_next_start\":false"
}

# The fields of an add that puts the files of the mod hk-voice back.
voice_back() {
  echo "\"issues_added\":[],\"issues_solved\":[$(voice_missing)],\"resumes\":[\"hk-voice\"],\"restored\":[\"hk-voice\"]"
}

# The reply to the dry run of the request $1.
dry_run() {
  case "$1" in
    *hk-voice*) does=$(voice_back) ;;
    *duel*)
      does='"issues_added":[],"issues_solved":[]'
      if [ "$(ja_state)" != on ]; then
        does="\"issues_added\":[$(waits_for_ja duel-arena)],\"issues_solved\":[],\"pauses\":[\"duel-arena\"]"
      fi ;;
    *) does="\"issues_added\":[{\"code\":\"M202\",\"severity\":\"warning\",\"mods\":[\"k1cp\",\"new-mod\"],\"file_count\":1,\"fixes\":[],\"untrusted_metadata\":$(theirs '"title":"new-mod replaces a conversation of k1cp"')}],\"issues_solved\":[]" ;;
  esac
  echo "$(same_rev),\"dry_run\":true,$does}"
}

while IFS= read -r line; do
  echo "$line" >> "$log"
  rest=${line#*\"id\":}
  id=${rest%%[!0-9]*}
  rest=${line#*\"op\":\"}
  op=${rest%%\"*}
  while [ -e "$log.hold" ]; do
    held=$(cat "$log.hold")
    case "$line" in *"$held"*) sleep 0.02 ;; *) break ;; esac
  done
  # The profile that the change is for. A batch names it at its start.
  case "$line" in *'"profile":"'*) target=$(field "$line" profile) ;; esac
  case "$mode:$op" in
    refuse:hello)
      refuse "$id" PERSON_ONLY "kjk refuses the actor You for this action when an AI coding tool runs the command." ;;
    crash:hello|crash_read:inspect|patch_crash:patch_values)
      printf 'The mod \342\200\256Red Saber is damaged.\n' >&2
      exit 1 ;;
    *:hello)
      reply "$id" '{"protocol":1,"person":true,"session":"serve-1"}'
      if [ "$mode" = "change" ]; then
        ai_change k1cp "Turned off k1cp."
      fi
      if [ "$mode" = "live" ]; then
        echo "{\"type\":\"state\",\"running\":true,\"playing\":[$playing],\"access\":{\"mode\":\"ask\",\"paused\":false},\"waiting\":[\"plan-1\"],\"clients\":[{\"id\":\"c1\",\"kind\":\"launcher\",\"name\":\"launcher\",\"since\":1},{\"id\":\"c2\",\"kind\":\"ai\",\"name\":\"Claude Code\",\"session\":\"mcp-1\",\"since\":1}],\"folders\":{$(folders)}}"
      fi ;;
    *:status)
      running=false
      now=
      k1="\"name\":\"${turn}Restored and fixed\",\"health\":$(health)"
      case "$active" in
        default-k1) k1="\"name\":\"Default\",\"health\":$(default_health)" ;;
        test) k1="\"name\":\"Test\",\"health\":$(default_health)" ;;
      esac
      if [ "$mode" = "live" ]; then running=true; now=$playing; fi
      slug="\"$active\""
      if [ -z "$active" ]; then slug=null; fi
      if [ "$mode" = "damaged" ] || [ -z "$active" ]; then k1='"name":null,"health":null'; fi
      reply "$id" "{\"rev\":$rev,\"running\":$running,\"playing\":[$now],\"games\":[{\"game\":\"k1\",\"active\":$slug,$k1},{\"game\":\"tsl\",\"active\":\"default-tsl\",\"name\":\"Default\",\"health\":$ready}]}" ;;
    *:profiles)
      first=false second=false third=false
      case "$active" in restored) second=true ;; default-k1) first=true ;; test) third=true ;; esac
      test=
      if [ -e "$log.test" ]; then
        test='{"slug":"test","name":"Test","game":"k1","active":'$third',"locked":false,"mods":1},'
      fi
      reply "$id" "[$test"'{"slug":"default-k1","name":"Default","game":"k1","active":'$first',"locked":false,"mods":1},{"slug":"restored","name":"'$turn'Restored and fixed","game":"k1","active":'$second',"locked":'$locked',"mods":4},{"slug":"default-tsl","name":"Default","game":"tsl","active":true,"locked":false,"mods":0}]' ;;
    *:access)
      case "$line" in
        *'"change":"pause"'*) ai_paused=true ;;
        *'"change":"resume"'*) ai_paused=false ;;
        *'"change":"'*) access=$(field "$line" change) ;;
      esac
      reply "$id" "{\"mode\":\"$access\",\"paused\":$ai_paused}" ;;
    *:history)
      mine=
      if [ "$rev" -gt 3 ]; then
        mine="{\"rev\":$rev,\"time\":2,$newest,\"profiles\":[\"restored\"],\"mods\":[\"robes\"],\"untrusted_metadata\":$(theirs '"summary":"Turned on robes."')},"
      fi
      reply "$id" "[$mine{\"rev\":3,\"time\":1,\"actor\":\"Claude Code\",\"ai\":true,\"session\":\"mcp-1\",\"profiles\":[\"restored\"],\"mods\":[\"k1cp\"],\"untrusted_metadata\":$(theirs '"summary":"Turned on k1cp."')},{\"rev\":2,\"time\":1,\"actor\":\"You\",\"ai\":false,\"profiles\":[\"default-tsl\"],\"mods\":[],\"untrusted_metadata\":$(theirs '"summary":"Turned off the Steam Workshop item 485537937."')}]" ;;
    *:list)
      case "$mode:$active:$line" in
        *'"game":"tsl"'*) reply "$id" "$(list_tsl)" ;;
        *'"profile":"default-k1"'*|*:default-k1:*'"game":"k1"'*)
          reply "$id" "$(list_other_k1 default-k1 Default 0)" ;;
        *'"profile":"test"'*|*:test:*'"game":"k1"'*)
          reply "$id" "$(list_other_k1 test Test 60)" ;;
        damaged:*) refuse "$id" BAD_REQUEST "The file of the profile restored is invalid." ;;
        *) reply "$id" "$(list_k1)" ;;
      esac ;;
    no_check:check)
      refuse "$id" IO "The full check stopped because of an error in kjk." ;;
    no_game:check)
      refuse "$id" GAME_NOT_FOUND "kjk cannot find KOTOR, so it cannot check the mods against the game's files." ;;
    *:check)
      case "$line" in
        *'"profile":"default-k1"'*|*'"profile":"test"'*)
          default_checked=$rev
          reply "$id" "{\"profile\":\"$(field "$line" profile)\",\"health\":$(default_health)}"
          continue ;;
      esac
      checked=$rev
      rm -f "$log.new_folder"
      if [ "$mode" = "slow_check" ]; then
        (sleep 0.5; reply "$id" "$(checked_health)") &
      else
        reply "$id" "$(checked_health)"
      fi ;;
    *:files)
      reply "$id" "{\"profile\":\"restored\",\"query\":\"vandar\",\"matches\":[{\"mod\":\"k1cp\",\"file_count\":1,\"untrusted_metadata\":$(theirs '"files":["vandar.dlg"]')}]}" ;;
    *:patch_values)
      values=$(cat "$(dirname "$log")/patch_values.json" 2> /dev/null)
      if [ -n "$values" ]; then
        reply "$id" "$values"
      else
        refuse "$id" BAD_REQUEST "bigger-blasters is off, and a patch is for two mods that the game loads."
      fi ;;
    *:profile_export)
      reply "$id" '{"profile":"restored","game":"k1","path":"/tmp/restored.kjkprofile","mods":2,"local_mods":1}' ;;
    *:apply)
      case "$mode:$line" in
        gone:*'"cmd":"workshop_'*)
          refuse "$id" MOD_NOT_FOUND "Steam has no item 485537937 on this computer." ;;
        gone:*'"cmd":"profile_import"'*)
          refuse "$id" BAD_REQUEST "The profile file is damaged." ;;
        patch_refused:*'"cmd":"patch"'*)
          refuse "$id" BAD_REQUEST "kjk cannot make a patch of k1cp and bigger-blasters, because the disk is full." ;;
        # `make_changes` reads only commands that start with "cmd".
        *'"cmd":"patch"'*)
          make_change "$line"
          edit "$id" "$effects" ;;
        *'"dry_run":true'*)
          reply "$id" "$(dry_run "$line")" ;;
        *'"cmd":"add"'*hk-voice*)
          reply "$id" "$(same_rev),$(voice_back)}"
          voice_there=true
          # The files of the mods changed, so the full check is old.
          checked=0 ;;
        *'"cmd":"profile_import"'*)
          edit "$id" ',"results":[{"changed":true,"profile":"imported","name":"Imported","game":"k1","matched":[{"layer":"k1cp","library":"k1cp@1.10.0"}],"missing":[]}]' ;;
        *)
          make_changes "$line"
          edit "$id" "$effects"
          if [ "$mode" = "ai_adds" ]; then
            ai_added=true
            ai_change quick-steps "Added quick-steps."
          fi ;;
      esac ;;
    *:library)
      reply "$id" "[{\"id\":\"k1cp\",\"version\":\"1.10.0\",\"layer_kind\":\"tsl_patch\",\"game\":\"k1\",\"files\":214,\"bytes\":52428800,\"added\":1,\"used_by\":[\"restored\"],\"untrusted_metadata\":$(theirs '"name":"K1 Community Patch","source":"k1cp-1.10.0.zip","options":[{"name":"Full install","description":"Every fix"},{"name":"Minimal","description":"Bug fixes only"}]')},{\"id\":\"robes\",\"version\":\"2\",\"layer_kind\":\"mod_folder\",\"game\":\"k1\",\"files\":12,\"bytes\":1048576,\"added\":2,\"used_by\":[],\"untrusted_metadata\":$(theirs '"name":"Robes","source":"robes.zip"')},{\"id\":\"old-robes\",\"version\":\"1\",\"layer_kind\":\"mod_folder\",\"game\":\"k1\",\"files\":12,\"bytes\":1048576,\"added\":3,\"used_by\":[],\"untrusted_metadata\":$(theirs '"name":"Old Robes","source":"old-robes.zip"')}]" ;;
    live:pending|plan_ja:pending)
      reply "$id" "[$(plan waiting)]" ;;
    *:pending)
      reply "$id" '[]' ;;
    conflict:approve|gone:approve)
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
        *duel*) reply "$id" "{\"kind\":\"kjk_mod\",\"id\":\"duel-arena\",\"game\":\"tsl\",\"files\":1,\"bytes\":142,\"untrusted_metadata\":$(theirs '"name":"Duel Arena","version":"1.2.0","options":[]')}" ;;
        *hk-voice*) reply "$id" "{\"kind\":\"plain_files\",\"id\":\"hk-voice\",\"game\":\"k1\",\"files\":3,\"bytes\":2048,\"untrusted_metadata\":$(theirs '"name":"HK Voice","version":"1.0"')}" ;;
        *tsl*) reply "$id" "{\"kind\":\"plain_files\",\"id\":\"tsl-mod\",\"game\":\"tsl\",\"files\":3,\"bytes\":2048,\"untrusted_metadata\":$(theirs '"name":"TSL Mod","version":"1.0"')}" ;;
        *) reply "$id" "{\"kind\":\"tsl_patch\",\"id\":\"new-mod\",\"game\":\"k1\",\"files\":20,\"bytes\":4096,\"untrusted_metadata\":$(theirs '"name":"New Mod","version":"2.1","options":[{"name":"Full install","description":"Adds 2 areas"},{"name":"Original music"}]')}" ;;
      esac ;;
    no_library:folders)
      case "$line" in
        *'"without_old_files":true'*)
          rest=${line#*\"library\":\"}
          to=${rest%%\"*}
          moved=",\"moved\":{\"from\":\"$library\",\"to\":\"$to\",\"files\":0,\"bytes\":0,\"profiles\":[\"restored\"],\"left_behind\":0}"
          library=$to
          library_there=true
          reply "$id" "{$(folders)$moved}" ;;
        *'"library":'*)
          refuse "$id" LIBRARY_MISSING "kjk cannot find the library folder $library, and the profile restored uses mods from it. The library stays where it is." ;;
        *)
          reply "$id" "{$(folders)}" ;;
      esac ;;
    no_mods:my_mods)
      refuse "$id" IO "kjk cannot read the folder of My mods." ;;
    *:my_mods)
      if [ "$mode" = "slow_mods" ]; then sleep 0.5; fi
      mods=$(cat "$(dirname "$log")/my_mods.json" 2> /dev/null)
      reply "$id" "${mods:-[]}" ;;
    *:folders)
      moved=
      case "$line" in
        *'"keep_downloads":true'*) keep_downloads=true ;;
        *'"keep_downloads":false'*) keep_downloads=false ;;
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
      effects=
      reply "$id" '{"batch":true}' ;;
    *:run)
      case "$line" in
        *broken*)
          broken=yes
          refuse "$id" BAD_REQUEST "bigger-blasters cannot be broken." ;;
        *)
          make_change "$line"
          reply "$id" '{"queued":1}' ;;
      esac ;;
    *:end)
      if [ -n "$broken" ]; then
        refuse "$id" BAD_REQUEST "The batch applies nothing, because one of its requests failed."
      else
        edit "$id" "$effects"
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

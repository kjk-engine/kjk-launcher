#!/bin/sh
# A stand-in for `kjk mod preview`, `kjk mod try` and `kjk mod pack`, for the
# tests of the launcher's window. Its answers have the shapes and the exit
# codes of the real commands. It works in the folder $STUB_MOD and adds each
# command line to the file `commands` there. A file with the command's name and
# `.env` has the variables of kjk that it got. The file `preview`, `try` or
# `pack` in that folder says how the command acts:
#   ok       does what the player wants (also without the file)
#   fail     cannot make the picture, and says why
#   mistake  finds a mistake in the mod that it should try or pack
#   words    prints words that the launcher cannot read, for each command
#   crash    a trial ends with an error of the game
#   wait     as ok, once there is a file with the command's name and `.go`.
#            It also ends when the test removes the folder.
#   lost     runs for ten minutes, and has no game any more
#   hang     runs for ten minutes. It starts a second program, as kjk does
#            for a picture and for a trial, and writes the number of that
#            program into a file with the command's name and `.pid`.
# After a picture, `my_mods` answers with the file my_mods.after.json, when
# the test wrote one.
what=$2
# The folder is the last word, after `--`.
for folder; do :; done
id=$(basename "$folder")
env | grep '^KJK_' > "$STUB_MOD/$what.env"
echo "$*" >> "$STUB_MOD/commands"
mode=$(cat "$STUB_MOD/$what" 2> /dev/null)
case "$mode" in
  hang)
    sleep 600 &
    echo $! > "$STUB_MOD/$what.half"
    mv "$STUB_MOD/$what.half" "$STUB_MOD/$what.pid"
    wait ;;
  lost)
    # The launcher looks for a program below this one, and there is none.
    exec sleep 600 ;;
  wait)
    . "$(dirname "$0")/stub_wait.sh"
    wait_for "$STUB_MOD/$what.go" "$STUB_MOD"
    [ -d "$STUB_MOD" ] || exit ;;
  words)
    echo "kjk says something else."
    exit 1 ;;
esac
trial="$STUB_MOD/kjk/mods/trials/1700000000000000-$id"
case "$what:$mode" in
  preview:fail)
    echo '{"error_code":"BAD_REQUEST","message":"The mod has no item, character, placeable, model or texture to draw.","ok":false}'
    exit 2 ;;
  preview:*)
    after="$STUB_MOD/my_mods.after.json"
    if [ -f "$after" ]; then mv "$after" "$STUB_MOD/my_mods.json"; fi
    echo "{\"game\":\"k1\",\"mod\":\"$id\",\"notes\":[],\"ok\":true,\"pictures\":[\"$trial/1.png\"],\"txi\":null,\"untrusted_metadata\":{\"shown\":[\"$id\"],\"untrusted\":true}}" ;;
  try:mistake)
    echo "{\"failure\":\"Correct what kjk mod check found, and try again.\",\"game\":\"k1\",\"log_files\":[],\"log_left_out\":0,\"mod\":\"$id\",\"notes\":[],\"ok\":true,\"pictures\":[],\"tried\":\"kjk did not start the game, because the mod has errors.\",\"untrusted_metadata\":{\"issues\":[\"$folder/rules/bad.toml: rulebook override parse error: TOML parse error at line 2, column 5\",\"  |\",\"2 | x = \",\"  |     ^\",\"string values must be quoted\"],\"log\":[],\"said\":[],\"shown\":[],\"untrusted\":true}}"
    exit 2 ;;
  try:crash)
    mkdir -p "$trial"
    echo "{\"failure\":\"The game ended with an error (exit status: 101).\",\"game\":\"k1\",\"log_files\":[\"$trial/log.txt\"],\"log_left_out\":0,\"mod\":\"$id\",\"notes\":[],\"ok\":true,\"pictures\":[],\"tried\":\"The game started.\",\"untrusted_metadata\":{\"issues\":[],\"last_message\":\"panicked at main.rs:1:1\",\"log\":[],\"said\":[],\"shown\":[],\"untrusted\":true}}"
    exit 2 ;;
  try:*)
    echo "{\"failure\":null,\"game\":\"k1\",\"log_files\":[\"$trial/log.txt\"],\"log_left_out\":0,\"mod\":\"$id\",\"notes\":[],\"ok\":true,\"pictures\":[],\"tried\":\"The game started.\",\"untrusted_metadata\":{\"issues\":[],\"last_message\":null,\"log\":[],\"said\":[],\"shown\":[],\"untrusted\":true}}" ;;
  pack:mistake)
    echo '{"diagnostics":[{"code":"KJK-M004","hint":"Correct the files that the message names.","message":"models/w_1.kjkmdl.toml: line 92: unclosed array, expected `]`","severity":"error"}],"schema_version":1,"status":"error"}'
    exit 2 ;;
  pack:*)
    echo "{\"bytes\":1401,\"converted\":[],\"entries\":3,\"left_out\":[],\"mod_digest\":\"0\",\"mod_id\":\"$id\",\"output\":\"$folder-0.1.0.kjkmod\",\"redistributable\":false,\"schema_version\":1,\"signed_by\":null,\"status\":\"ok\",\"version\":\"0.1.0\",\"warnings\":[]}" ;;
esac

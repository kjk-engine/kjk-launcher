#!/bin/sh
# A stand-in for `kjk mod preview`, `kjk mod try` and `kjk mod pack`, for the
# tests of the launcher's window. Its answers have the shapes and the exit
# codes of the real commands. It works in the folder $STUB_MOD and adds each
# command line to the file `commands` there. The file `preview`, `try` or
# `pack` in that folder says how the command acts:
#   ok       does what the player wants (also without the file)
#   fail     cannot do it, and says why
#   mistake  finds a mistake in the mod
#   words    prints words that the launcher cannot read
#   crash    a trial ends with an error of the game
#   wait     as ok, once there is a file with the command's name and `.go`
#   hang     never ends. It starts a second program, as kjk does for a
#            picture and for a trial, and writes the number of that program
#            into a file with the command's name and `.pid`.
# After a picture, `my_mods` answers with the file my_mods.after.json, when
# the test wrote one.
what=$2
folder=$3
id=$(basename "$folder")
echo "$*" >> "$STUB_MOD/commands"
mode=$(cat "$STUB_MOD/$what" 2> /dev/null)
case "$mode" in
  hang)
    sleep 600 &
    echo $! > "$STUB_MOD/$what.half"
    mv "$STUB_MOD/$what.half" "$STUB_MOD/$what.pid"
    wait ;;
  wait)
    while [ ! -f "$STUB_MOD/$what.go" ]; do sleep 0.05; done ;;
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
  *) exit 2 ;;
esac

#!/bin/sh
# A stand-in for `kjk mod try`, for the tests of the launcher's window. Its
# answers have the shapes and the exit codes of the real command. It works in
# the folder $STUB_TRY and adds each command line to the file `trials` there.
# The file `try.env` has the variables of kjk that it got. The file `try` says
# how the trial goes:
#   ok       ends well (also without the file)
#   mistake  finds a mistake in the mod
#   words    prints words that the launcher cannot read
#   crash    ends with an error of the game
#   wait     as ok, once there is a file `try.go`. It also ends when the test
#            removes the folder.
#   lost     runs for ten minutes, and has no game any more
#   hang     runs for ten minutes. It starts a second program, as kjk does, and
#            writes the number of that program into the file `try.pid`.
# The folder of the mod is the last word, after `--`.
for folder; do :; done
id=$(basename "$folder")
env | grep '^KJK_' > "$STUB_TRY/try.env"
echo "$*" >> "$STUB_TRY/trials"
mode=$(cat "$STUB_TRY/try" 2> /dev/null)
case "$mode" in
  hang)
    sleep 600 &
    echo $! > "$STUB_TRY/try.half"
    mv "$STUB_TRY/try.half" "$STUB_TRY/try.pid"
    wait ;;
  lost)
    # The launcher looks for a program below this one, and there is none.
    exec sleep 600 ;;
  wait)
    . "$(dirname "$0")/stub_wait.sh"
    wait_for "$STUB_TRY/try.go" "$STUB_TRY"
    [ -d "$STUB_TRY" ] || exit ;;
  words)
    echo "kjk says something else."
    exit 1 ;;
esac
trial="$STUB_TRY/kjk/mods/trials/1700000000000000-$id"
case "$mode" in
  mistake)
    echo "{\"failure\":\"Correct what kjk mod check found, and try again.\",\"game\":\"k1\",\"log_files\":[],\"log_left_out\":0,\"mod\":\"$id\",\"notes\":[],\"ok\":true,\"pictures\":[],\"tried\":\"kjk did not start the game, because the mod has errors.\",\"untrusted_metadata\":{\"issues\":[\"$folder/rules/bad.toml: rulebook override parse error: TOML parse error at line 2, column 5\",\"  |\",\"2 | x = \",\"  |     ^\",\"string values must be quoted\"],\"log\":[],\"said\":[],\"shown\":[],\"untrusted\":true}}"
    exit 2 ;;
  crash)
    mkdir -p "$trial"
    echo "{\"failure\":\"The game ended with an error (exit status: 101).\",\"game\":\"k1\",\"log_files\":[\"$trial/log.txt\"],\"log_left_out\":0,\"mod\":\"$id\",\"notes\":[],\"ok\":true,\"pictures\":[],\"tried\":\"The game started.\",\"untrusted_metadata\":{\"issues\":[],\"last_message\":\"panicked at main.rs:1:1\",\"log\":[],\"said\":[],\"shown\":[],\"untrusted\":true}}"
    exit 2 ;;
  *)
    echo "{\"failure\":null,\"game\":\"k1\",\"log_files\":[\"$trial/log.txt\"],\"log_left_out\":0,\"mod\":\"$id\",\"notes\":[],\"ok\":true,\"pictures\":[],\"tried\":\"The game started.\",\"untrusted_metadata\":{\"issues\":[],\"last_message\":null,\"log\":[],\"said\":[],\"shown\":[],\"untrusted\":true}}" ;;
esac

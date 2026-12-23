# For the stand-ins of kjk that wait until a test lets them go on.
#   . stub_wait.sh; wait_for <file> <folder of the test>
# It waits for the file. It also ends when the test removes its folder, or
# when the test program is gone. That program started the stand-in.
wait_for() {
  while [ -d "$2" ] && [ ! -f "$1" ] && kill -0 "$PPID" 2> /dev/null; do
    sleep 0.05
  done
}

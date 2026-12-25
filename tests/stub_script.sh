#!/bin/sh
# A stand-in for a program whose lines each test writes itself. A test starts
# it through a link, and the shell lines are in the file `<link>.lines`. All
# tests share this file, because macOS checks each new program for seconds
# when many of them start at the same time.
. "$0.lines"

#!/bin/sh
# In the place of a program that reads files: one that never answers. A
# file and not written by its test, since Linux won't start what is still
# being written, by whatever thread.
echo $$ >>"$(dirname "$0")/pids"
exec /bin/sleep 60

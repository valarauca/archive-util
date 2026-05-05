#!/bin/bash
declare SCRIPT_PATH="$(cd -- "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
declare SCHEMA="${SCRIPT_PATH}/../schema.sql"
declare QUERY="$(cat "${1}")"

/usr/bin/sqlite3 ":memory:" <<EOF
.read "$SCHEMA"
EXPLAIN QUERY PLAN
$QUERY;
EOF
declare -i rc=$?
echo $?
exit $rc

#!/bin/bash
# Runs jobs from standard input, three sandboxes at a time. Each line: <condition> <entries> <task> <label> [VAR=value ...]
O=${OUT:?}; mkdir -p "$O"; export O B=$(dirname "$(readlink -f "$0")")
sed 's/ *$//' | nl -ba -w3 -nrz | xargs -P3 -L1 bash -c 'i=$1; c=$2; n=$3; t=$4; l=$5; shift 5; env "$@" "$B/run.sh" $c $n $t $l > "$O/$i.jsonl" 2> "$O/$i.err"' _

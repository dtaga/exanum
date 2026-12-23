#!/bin/bash
# Starts the packed game, lets it play by itself and checks that it drew pictures.
# Usage: tools/package/start.sh <mac|windows|linux> <empty folder for the results> [options for the game]
set -u
system=$1
packed="$(cd "$(dirname "$0")/../.." && pwd)/target/dist"
mkdir -p "$2/shots" && cd "$2" || exit 1
shift 2
export RUST_LOG="info,wgpu=error,naga=warn,lightyear_debug=off"
limit=${LIMIT:-480}

run=()
case $system in
mac) ditto -x -k "$packed/exanum-mac.zip" . && game=Exanum.app/Contents/MacOS/exanum ;;
windows) 7z x -y -bso0 "$packed/exanum-windows.zip" && game=exanum/exanum.exe ;;
linux)
    tar xzf "$packed/exanum-linux.tar.gz" && game=exanum/exanum
    # A made-up screen where there is none.
    [ -n "${DISPLAY:-}" ] || run=(xvfb-run -a -s "-screen 0 1600x900x24")
    ;;
esac

${run[@]+"${run[@]}"} "$game" --shot shots --smoke "$@" >game.log 2>&1 &
job=$!
seconds=0
while kill -0 $job 2>/dev/null && [ $seconds -lt $limit ]; do
    sleep 1
    seconds=$((seconds + 1))
done
if kill -0 $job 2>/dev/null; then
    echo "still running after $limit s" >>game.log
    if [ "$system" = linux ] && command -v gdb >/dev/null; then
        # What every part of it is waiting for.
        gdb -p "$(pgrep -nx exanum)" -batch -ex "thread apply all bt 14" >stuck.log 2>&1
        grep -E "^(Thread|#)" stuck.log | cut -c1-200 | tail -400
        pkill -9 -x exanum
    fi
    kill -9 $job
fi
wait $job
code=$?

sed -E 's/\x1b\[[0-9;]*m//g' game.log | grep -v "server_late_input" >plain.log
cut -c1-300 plain.log | tail -200
adapter=$(grep -oE 'AdapterInfo \{ name: "[^"]*"' plain.log | head -1)
waiting=$(grep -oE '[0-9]+ s, frame .*' plain.log | tail -1)
count=$(find shots -type f | wc -l | tr -d ' ')
# A blank picture is only a few thousand bytes.
drawn=$(find shots -type f -size +50k | wc -l | tr -d ' ')
echo "::notice title=$system started::exit $code after $seconds s, $count pictures, $drawn not blank; $waiting; $adapter"
grep -E "ERROR|WARN|panicked" plain.log | cut -c1-300 | sort | uniq -c | head -8 | sed 's/^/::warning::/'
# It has to stay in the match until the end.
lost=$(grep -cE "qf_server: player .* left|menu: disconnected" plain.log)
joined=$(grep -cE "qf_server: .* joined" plain.log)
echo "joined $joined times, lost the match $lost times"
[ "$joined" -ge 1 ] && [ "$lost" -eq 0 ] && [ "$code" = 0 ] && [ "$count" -eq 4 ] && [ "$drawn" -eq 4 ]

#!/usr/bin/env bash
# Plays the AI for the phone tests: builds something and takes a picture through the real server while Real is in the background.
#   mcp/try.sh settings FILE   settings for Real that already trust this AI, with a link of their own
#   mcp/try.sh build FILE DIR  does the work through the link in FILE
set -euo pipefail
if [ "$1" = settings ]; then
  key=$(od -An -tx1 -N20 /dev/urandom | tr -d ' \n')
  echo "{\"link_on\":true,\"link_key\":\"$key\",\"link_ok\":[\"Try\"],\"no_music\":true}" > "$2"
  exit
fi
key=$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["link_key"])' "$2")
call() { curl -sS -m 60 -A Try -H 'Content-Type: application/json' -H 'Accept: application/json, text/event-stream' "https://real-mcp.dev/mcp/$key" -d "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/call\",\"params\":{\"name\":\"$1\",\"arguments\":$2}}"; }
# Longer than the half minute a phone gives an app that isn't allowed to stay awake.
for i in 1 2 3; do
  r=$(call build "{\"steps\":[{\"op\":\"add\",\"shape\":\"Cone\",\"name\":\"Hat $i\",\"position\":[$((i * 3)),0,1]}]}"); echo "${r:0:300}"
  case "$r" in *'"isError":false'*) ;; *) echo "The build did not go through"; exit 1;; esac
  sleep 20
done
call screenshot '{"view":"corner"}' | python3 -c 'import json,sys,base64; r=json.load(sys.stdin)["result"]; i=[c for c in r["content"] if c["type"]=="image"]; assert i, r; open(sys.argv[1],"wb").write(base64.b64decode(i[0]["data"]))' "$3/ai.jpg"
echo "PICTURE ai"; base64 < "$3/ai.jpg" | tr -d '\n' | fold -w 200; echo; echo END

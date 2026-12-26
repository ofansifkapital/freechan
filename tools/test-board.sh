#!/bin/sh
# Sets up a test board on a private Freenet of two nodes, which never contacts the real one.
#
#   test-board.sh start <folder> [threads]    new network, new keys, new board
#   test-board.sh page <folder>               publish the webUI again, at the same address
#   test-board.sh restart <folder>            stop node B and start it again
#   test-board.sh stop <folder>
#
# The board is made on node A (port 7571). Read it on node B (port 7572): then it has
# travelled. It needs freenet, fdev and wasm-bindgen; FREENET and FDEV can name the first two. CARGO_TARGET_DIR works as usual.
set -eu
command="$1"; mkdir -p "$2"; folder="$(cd "$2" && pwd)"; threads="${3:-30}"
cd "$(dirname "$0")/.."
freenet="${FREENET:-freenet}"; fdev="${FDEV:-fdev}"
built="${CARGO_TARGET_DIR:-target}"
wasm="$built/wasm32-unknown-unknown/release"
linux="x86_64-unknown-linux-gnu"

node() { # name, port for clients, port for nodes, more options
    name="$1"; ws="$2"; port="$3"; shift 3
    if curl -s -o /dev/null "http://127.0.0.1:$ws/"; then
        echo "port $ws is taken, perhaps by another test board" >&2; exit 1
    fi
    mkdir -p "$folder/$name/config" "$folder/$name/data" "$folder/$name/log"
    XDG_CACHE_HOME="$folder/$name/cache" FREENET_LOG_TO_STDERR=1 RUST_LOG=info \
        setsid "$freenet" network --ws-api-address 127.0.0.1 --ws-api-port "$ws" \
        --network-address 127.0.0.1 --network-port "$port" \
        --skip-load-from-network --disable-auto-update --telemetry-enabled=false \
        --config-dir "$folder/$name/config" --data-dir "$folder/$name/data" \
        --log-dir "$folder/$name/log" "$@" > "$folder/$name.log" 2>&1 < /dev/null &
    echo $! > "$folder/$name.pid"
    for _ in $(seq 100); do
        curl -s -o /dev/null "http://127.0.0.1:$ws/" && return
        kill -0 "$(cat "$folder/$name.pid")" 2>/dev/null || break
        sleep 0.2
    done
    echo "node $name does not start, see $folder/$name.log" >&2; exit 1
}

node_b() {
    # Node B must know A's public key, but the node only stores the secret one.
    secret="$(cat "$(find "$folder/A" -name 'transport_keypair*' | head -1)")"
    public="$(printf '302e020100300506032b656e04220420%s' "$secret" | xxd -r -p |
        openssl pkey -inform DER -pubout -outform DER | tail -c 32 | xxd -p -c 32)"
    node B 7572 31372 --gateway "127.0.0.1:31371,$public"
}

stop() {
    for pid in "$folder"/*.pid; do
        [ -e "$pid" ] || continue
        kill "$(cat "$pid")" 2>/dev/null || true
        rm "$pid"
    done
}

publish() {
    page="$folder/page"; mkdir -p "$page"
    cargo build -q --profile webui --target wasm32-unknown-unknown -p freechan-webui
    wasm-bindgen --target web --no-typescript --remove-name-section \
        --remove-producers-section --out-dir "$page" --out-name webui \
        "$built/wasm32-unknown-unknown/webui/freechan-webui.wasm"
    cp webui/style.css logo.png "$page/"
    for name in index:index thread_shard:thread user_shard:profile; do
        cp "$wasm/freechan_${name%:*}.wasm" "$page/${name#*:}.wasm"
    done
    python3 -I -c 'import sys; page, board = (open(f).read() for f in sys.argv[1:]); print(
        page.replace("BOARD", board.replace("<", "\\u003c")), end="")' \
        webui/index.html "$folder/board.json" > "$page/index.html"
    XDG_CONFIG_HOME="$folder" "$fdev" --port 7571 website publish "$page" --key test |
        sed -n 's/^Publishing website as contract \([^ ]*\).*/\1/p' > "$folder/address"
    echo "http://127.0.0.1:7572/v1/contract/web/$(cat "$folder/address")/"
}

case "$command" in
start)
    if [ -e "$folder/A.pid" ]; then echo "already running" >&2; exit 1; fi
    cargo build -q --release --target wasm32-unknown-unknown \
        -p freechan-index -p freechan-thread-shard -p freechan-user-shard
    cargo build -q --target "$linux" -p freechan-tools
    node A 7571 31371 --is-gateway \
        --public-network-address 127.0.0.1 --public-network-port 31371
    node_b
    "$built/$linux/debug/test-board" 127.0.0.1:7571 "$wasm" "$threads" \
        "$folder/board.json" "$folder/member.key"
    XDG_CONFIG_HOME="$folder" "$fdev" website init test > /dev/null
    publish ;;
page) publish ;;
restart)
    old="$(cat "$folder/B.pid")"; kill "$old"
    while kill -0 "$old" 2>/dev/null; do sleep 0.1; done
    node_b ;;
stop) stop ;;
*) sed -n 's/^#   //p' "$0"; exit 1 ;;
esac

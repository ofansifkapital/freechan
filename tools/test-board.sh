#!/bin/sh
# Sets up a test board on a private Freenet of two nodes, which never contacts the real one.
#
#   test-board.sh start <folder> [threads]    new network, new keys, new board
#   test-board.sh page <folder>               publish the webUI again, at the same address
#   test-board.sh move <folder>               move the board to other contracts, with the same rules
#   test-board.sh admin <folder> <command> <...>   freechan-admin, with what follows the folder
#   test-board.sh restart <folder>            stop node B and start it again
#   test-board.sh stop <folder>
#
# The board is made on node A (port 7571). Read it on node B (port 7572): then it has
# travelled. Its keys are in agents of their own, so `freechan-admin` works on it too. It needs
# OpenSSH, wasm-bindgen, and freenet, which FREENET can name. CARGO_TARGET_DIR works as usual.
set -eu
command="${1}"; mkdir -p "${2}"; folder="$(cd "${2}" && pwd)"; threads="${3:-30}"
cd "$(dirname "${0}")/.."
freenet="${FREENET:-freenet}"
linux="x86_64-unknown-linux-gnu"
programs="${CARGO_TARGET_DIR:-target}/${linux}/debug"

node() { # name, port for clients, port for nodes, more options
    name="${1}"; ws="${2}"; port="${3}"; shift 3
    if curl -s -o /dev/null "http://127.0.0.1:${ws}/"; then
        echo "port ${ws} is taken, perhaps by another test board" >&2; exit 1
    fi
    mkdir -p "${folder}/${name}/config" "${folder}/${name}/data" "${folder}/${name}/log"
    XDG_CACHE_HOME="${folder}/${name}/cache" FREENET_LOG_TO_STDERR=1 RUST_LOG=info \
        setsid "${freenet}" network --ws-api-address 127.0.0.1 --ws-api-port "${ws}" \
        --network-address 127.0.0.1 --network-port "${port}" \
        --skip-load-from-network --disable-auto-update --telemetry-enabled=false \
        --config-dir "${folder}/${name}/config" --data-dir "${folder}/${name}/data" \
        --log-dir "${folder}/${name}/log" "${@}" > "${folder}/${name}.log" 2>&1 < /dev/null &
    echo ${!} > "${folder}/${name}.pid"
    for _ in $(seq 100); do
        curl -s -o /dev/null "http://127.0.0.1:${ws}/" && return
        kill -0 "$(cat "${folder}/${name}.pid")" 2>/dev/null || break
        sleep 0.2
    done
    echo "node ${name} does not start, see ${folder}/${name}.log" >&2; exit 1
}

node_b() {
    # Node B must know A's public key, but the node only stores the secret one.
    secret="$(cat "$(find "${folder}/A" -name 'transport_keypair*' | head -1)")"
    public="$(printf '302e020100300506032b656e04220420%s' "${secret}" | xxd -r -p |
        openssl pkey -inform DER -pubout -outform DER | tail -c 32 | xxd -p -c 32)"
    node B 7572 31372 --gateway "127.0.0.1:31371,${public}"
}

# Throwaway keys. Never the agent in SSH_AUTH_SOCK, which is the user's own.
agents() {
    mkdir -p "${folder}/keys"
    for name in admin issuer page; do
        kill -0 "$(cat "${folder}/${name}.pid" 2>/dev/null)" 2>/dev/null && continue
        rm -f "${folder}/${name}.agent"
        [ -e "${folder}/keys/${name}" ] || ssh-keygen -q -t ed25519 -N "" -C "${name}" -f "${folder}/keys/${name}"
        setsid ssh-agent -D -a "${folder}/${name}.agent" > /dev/null 2>&1 < /dev/null &
        echo ${!} > "${folder}/${name}.pid"
        until [ -S "${folder}/${name}.agent" ]; do sleep 0.1; done
        SSH_AUTH_SOCK="${folder}/${name}.agent" ssh-add -q "${folder}/keys/${name}"
    done
}

admin() { # a command, and what follows the folder
    command="${1}"; shift
    echo yes | "${programs}/freechan-admin" "${command}" "${folder}" "${@}" > "${folder}/admin.log" 2>&1 ||
        { cat "${folder}/admin.log" >&2; exit 1; }
}

stop() {
    for pid in "${folder}"/*.pid; do
        [ -e "${pid}" ] || continue
        kill "$(cat "${pid}")" 2>/dev/null || true
        rm "${pid}"
    done
}

publish() {
    tools/build.sh page "${folder}"
    agents
    admin page
    echo "http://127.0.0.1:7572/v1/contract/web/$(cat "${folder}/address")/"
}

case "${command}" in
start)
    if [ -e "${folder}/A.pid" ]; then echo "already running" >&2; exit 1; fi
    tools/build.sh contracts "${folder}/built"
    tools/build.sh delegates "${folder}/built"
    for file in delegates/built/*.wasm; do
        cmp "${folder}/built/$(basename "${file}")" "${file}" || {
            echo "the delegates in the repository were not built from this source" >&2; exit 1
        }
    done
    cargo build -q --target "${linux}" -p freechan-tools
    node A 7571 31371 --is-gateway \
        --public-network-address 127.0.0.1 --public-network-port 31371
    node_b
    agents
    echo 0 > "${folder}/keys/page.number"
    admin start 127.0.0.1:7571 "${folder}/keys" "${folder}/built" testboard "a motto for tests" test
    admin approve "${folder}/issuer.pub"
    admin room "https://freenet.org/open#River/?room=Room"
    "${programs}/test-board" "${folder}" "${threads}"
    publish ;;
page) publish ;;
move)
    # A section that says nothing makes another file of the same program.
    rm -rf "${folder}/moved"; mkdir "${folder}/moved"
    for name in index thread reputation profile; do
        cp "${folder}/contracts/${name}.wasm" "${folder}/moved/"
        printf '\000\005\004next' >> "${folder}/moved/${name}.wasm"
    done
    agents
    admin move "${folder}/moved"
    publish ;;
admin) shift 2; agents; admin "${@}" ;;
restart)
    old="$(cat "${folder}/B.pid")"; kill "${old}"
    while kill -0 "${old}" 2>/dev/null; do sleep 0.1; done
    node_b ;;
stop) stop ;;
*) sed -n 's/^#   //p' "${0}"; exit 1 ;;
esac

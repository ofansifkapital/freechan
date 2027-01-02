#!/bin/sh
# Builds what goes to other computers. The same source gives the same files in any folder and
# under any account, and they do not name either.
#
#   build.sh contracts <folder>    the contracts: index, thread, reputation, profile and page, as .wasm
#   build.sh page <board>          the webUI of the board in this folder, as page.tar.xz there
#   build.sh delegates <folder>    the delegates, as .wasm
#   build.sh tools <folder>        freechan-admin, and in raspberry-pi the one for a Raspberry Pi
#
# contracts/built holds the contracts that boards use. Another file there gives every box a new
# address, and another delegates/built/skeletonkey-delegate.wasm logs everyone out. CARGO_TARGET_DIR works as usual. "page" needs wasm-bindgen.
set -eu
export LC_ALL=C
command="${1:-}"; [ ${#} = 2 ] || { sed -n 's/^#   //p' "${0}"; exit 1; }
mkdir -p "${2}"; folder="$(cd "${2}" && pwd)"
cd "$(dirname "${0}")/.."
built="${CARGO_TARGET_DIR:-target}"
wasm=wasm32-unknown-unknown; linux=x86_64-unknown-linux-musl; pi=aarch64-unknown-linux-musl
# A program holds the names of its source files, to say where it failed.
export RUSTFLAGS="--remap-path-prefix=${CARGO_HOME:-${HOME}/.cargo}=/cargo --remap-path-prefix=${PWD}=/freechan"

case "${command}" in
contracts)
    cargo build -q --release --target ${wasm} \
        -p freechan-index -p freechan-thread-shard -p freechan-reputation \
        -p freechan-profile -p freechan-page
    for name in index:index thread_shard:thread reputation:reputation profile:profile page:page; do
        cp "${built}/${wasm}/release/freechan_${name%:*}.wasm" "${folder}/${name#*:}.wasm"
    done ;;
delegates)
    for name in freechan skeletonkey; do
        cargo build -q --release --target ${wasm} -p "${name}-delegate"
        cp "${built}/${wasm}/release/${name}_delegate.wasm" "${folder}/${name}-delegate.wasm"
    done ;;
page)
    grep -q '"profile":' "${folder}/board.json" || {
        echo "this board has no profiles yet: first, freechan-admin move ${folder} contracts/built" >&2; exit 1
    }
    # An old one must not stay when this fails.
    page="${folder}/page"; rm -rf "${page}" "${folder}/page.tar.xz"; mkdir -p "${page}/new"
    cargo build -q --profile webui --target ${wasm} -p freechan-webui
    wasm-bindgen --target web --no-typescript --remove-name-section \
        --remove-producers-section --out-dir "${page}/new" --out-name webui \
        "${built}/${wasm}/webui/freechan-webui.wasm"
    cp logo.png "${page}/"
    cp webui/style.css "${page}/new/"
    cp delegates/built/*.wasm "${page}/new/"
    # A client makes new boxes from these.
    for name in index thread reputation profile; do cp "${folder}/contracts/${name}.wasm" "${page}/new/"; done
    # Browsers may keep these files for days, so each build has names of its own. Only for
    # index.html does Freenet tell them not to.
    build="$({
        cat webui/index.html "${folder}/board.json"
        cd "${page}/new"; find . -type f | sort | xargs cat
    } | sha256sum | cut -c 1-16)"
    mv "${page}/new" "${page}/${build}"
    python3 -I -c 'import sys; page, board = (open(f).read() for f in sys.argv[1:3]); print(
        page.replace("BUILD", sys.argv[3]).replace("BOARD", board.replace("<", "\\u003c")), end="")' \
        webui/index.html "${folder}/board.json" "${build}" > "${page}/index.html"
    tar --format=ustar --sort=name --owner=0 --group=0 --numeric-owner --mtime=@0 \
        --mode=u=rwX,go=rX -C "${page}" -cf "${folder}/page.tar" .
    xz -9 --force "${folder}/page.tar" ;;
tools)
    export CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER=rust-lld
    export CARGO_TARGET_AARCH64_UNKNOWN_LINUX_MUSL_LINKER=rust-lld
    rustup -q target add ${pi}
    cargo build -q --release -p freechan-tools --bin freechan-admin --target ${linux} --target ${pi}
    mkdir -p "${folder}/raspberry-pi"
    cp "${built}/${linux}/release/freechan-admin" "${folder}/"
    cp "${built}/${pi}/release/freechan-admin" "${folder}/raspberry-pi/" ;;
*) sed -n 's/^#   //p' "${0}"; exit 1 ;;
esac

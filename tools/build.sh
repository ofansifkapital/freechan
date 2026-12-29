#!/bin/sh
# Builds what goes to other computers. The same source gives the same files in any folder and
# under any account, and they do not name either.
#
#   build.sh contracts <folder>    the contracts: index, thread, profile, reputation and page, as .wasm
#   build.sh page <board>          the webUI of the board in this folder, as page.tar.xz there
#   build.sh delegate <folder>     what keeps a member logged in, as freechan-delegate.wasm
#   build.sh tools <folder>        freechan-annals (also for a Raspberry Pi) and freechan-admin
#
# contracts/built holds the contracts that boards use. Another file there gives every box a new
# address, and another delegate/freechan-delegate.wasm logs everyone out. CARGO_TARGET_DIR works as usual. "page" needs wasm-bindgen.
set -eu
export LC_ALL=C
command="${1:-}"; [ ${#} = 2 ] || { sed -n 's/^#   //p' "${0}"; exit 1; }
mkdir -p "${2}"; folder="$(cd "${2}" && pwd)"
cd "$(dirname "${0}")/.."
built="${CARGO_TARGET_DIR:-target}"
wasm=wasm32-unknown-unknown; pi=aarch64-unknown-linux-musl; server=x86_64-unknown-linux-musl
# A program holds the names of its source files, to say where it failed.
export RUSTFLAGS="--remap-path-prefix=${CARGO_HOME:-${HOME}/.cargo}=/cargo --remap-path-prefix=${PWD}=/freechan"

case "${command}" in
contracts)
    cargo build -q --release --target ${wasm} \
        -p freechan-index -p freechan-thread-shard -p freechan-user-shard -p freechan-reputation \
        -p freechan-page
    for name in index:index thread_shard:thread user_shard:profile reputation:reputation page:page; do
        cp "${built}/${wasm}/release/freechan_${name%:*}.wasm" "${folder}/${name#*:}.wasm"
    done ;;
delegate)
    cargo build -q --release --target ${wasm} -p freechan-delegate
    cp "${built}/${wasm}/release/freechan_delegate.wasm" "${folder}/freechan-delegate.wasm" ;;
page)
    # An old one must not stay when this fails.
    page="${folder}/page"; rm -rf "${page}" "${folder}/page.tar.xz"; mkdir -p "${page}/new"
    cargo build -q --profile webui --target ${wasm} -p freechan-webui
    wasm-bindgen --target web --no-typescript --remove-name-section \
        --remove-producers-section --out-dir "${page}/new" --out-name webui \
        "${built}/${wasm}/webui/freechan-webui.wasm"
    cp logo.png "${page}/"
    cp webui/style.css "${page}/new/"
    cp delegate/freechan-delegate.wasm "${page}/new/delegate.wasm"
    # A client makes new boxes from these.
    for name in index thread profile reputation; do cp "${folder}/contracts/${name}.wasm" "${page}/new/"; done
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
    export CARGO_TARGET_AARCH64_UNKNOWN_LINUX_MUSL_LINKER=rust-lld
    export CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER=rust-lld
    cargo build -q --release -p freechan-tools --bin freechan-annals --target ${pi} --target ${server}
    cargo build -q --release -p freechan-tools --bin freechan-admin --target ${server}
    cp "${built}/${pi}/release/freechan-annals" "${folder}/freechan-annals-pi"
    for name in annals admin; do cp "${built}/${server}/release/freechan-${name}" "${folder}/"; done ;;
*) sed -n 's/^#   //p' "${0}"; exit 1 ;;
esac

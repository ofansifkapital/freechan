# freechan

Software for running an imageboard on [Freenet](https://freenet.org), where the computers
of its readers hold the board and no company or central server does. It is modelled on
[sofiechan](https://sofiechan.com).

**freechan is not ready to use.** The contracts, which hold the posts, work but still
change. The part you see in your browser is being rewritten.

**Keep the threads you start.** A thread stays only while somebody's node keeps it. The button "Keep" at the top of a thread
makes your own node do that, with all pictures, also when your browser is closed. If you keep a lot, give Freenet more
room than its 5 GB: `max-hosting-disk` in its `config.toml`, in bytes.

- [What freechan is](docs/what-freechan-is.md), and for whom.
- [How it works](docs/design.md), and why.
- [How we work on it](AGENTS.md), and [what comes next](HANDOFF.md).

## Build

You need [Rust](https://rustup.rs) and
[cargo-make](https://github.com/sagiegurari/cargo-make).

```
cargo make test
tools/build.sh
```

## Licence

GNU General Public License, version 3. See [LICENSE](LICENSE).

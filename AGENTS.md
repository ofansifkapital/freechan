# AGENTS.md

How agents work on freechan, an imageboard on Freenet.

**Freenet** always means the project led by Ian Clarke at <https://freenet.org>, a
network that runs programs called contracts. It was once called Locutus. The older
Freenet, which he also started, is now called **Hyphanet**. That is a different network
with different software, so nothing you know about it applies here.

Read these first:

1. `docs/what-freechan-is.md`: what we are building, and for whom.
2. `HANDOFF.md`: what is decided, and which session is next. It names the commit it was
   written on. Run `git log --oneline <that commit>..HEAD`: anything beyond the handoff
   itself and its merge means that it may be out of date.

## How we work

- One topic per session. Discuss and decide with the user before writing code.
- The user is not a programmer. Use plain language, without talking down, and ask one
  question at a time.
- Keep freechan itself spartan: the least code, the fewest files and the shortest
  documents that do the job. Remove what a change makes useless. If a small feature
  needs real complexity, stop and ask. Never leave out a check that protects posts or
  keys.
- Tests and the tools for them may be as capable as they need to be.
- Define once, use many times. Before writing a function, search for one that does the job
  or nearly does, and reuse or extend it. Never keep two versions of the same thing.
- Use what exists before writing our own: Rust and the browser first, then Freenet's own
  libraries, then well-known packages. Never write our own cryptography. A new package
  must save more than it costs: someone else's code can break, or be tampered with.
- Say how a fact is known: tested, read in the source, or assumed. Older documents here
  are claims to check, not the truth.
- Prove a bug with a test that fails, then fix it.
- In shell scripts, documents and answers, always write variables in braces: `${var_name}`, lowercase, for one of
  the script's own, `${ENV_VAR_NAME}` for one from the environment, and also `${1}` and `${@}`.
- Test the webUI in a real browser, as Freenet serves it, not on the development server.
- When a session's work is finished, a fresh agent reviews it.
- While the user is away, do only work that is already decided.
- End each session by rewriting `HANDOFF.md` from scratch and committing it last. It starts
  with three lines: `Written on commit:` (the last commit before it), `Date:` and `Branch:`.

## Never

- Never publish to the real Freenet, or delete anything that has no copy, unless the user
  is there and has said yes.
- Never handle the real keys. The user alone holds them, offline.
- Never contact the git remote, and never commit to `master`. The user pushes and merges.
- Never write about the people or the community behind a board, or the reasons for it.
  This repository is public. Do not write the address of our website or server either:
  say "our website" or "our VPS".

## Git

- Work on a branch: `claude/<topic>` for Claude, and its own prefix for any other agent.
- One logical change per commit, in the Conventional Commits style (`fix: ...`,
  `docs(handoff): ...`). In the body, say why, and what was checked.
- End the message with `Assisted-by: <agent name>`. Do not add `Co-Authored-By`.
- Commit unsigned, under the agent's own name, always spelled the same: "Claude", not
  "Claude Code". The email must not name the user's computer. The time zone
  must be UTC. Use flags on the command, and do not change the git configuration:

  ```
  TZ=UTC git -c user.name="Claude" -c user.email="noreply@anthropic.com" \
    -c commit.gpgsign=false commit
  ```

How a branch reaches `master`:

1. The agent commits in this clone. The user pushes the branch to their own server, which
   is `origin` here.
2. On another machine, the user merges it into `master` with a signed merge commit, pushes
   that to the server and to GitHub, and deletes the merged branch on the server. In that
   clone, `origin` is GitHub, and the server is a remote of its own.
3. The user pulls and prunes here, then starts the next session. The agent deletes its own
   merged local branches.

Our history before 25 December 2026 is private. Never bring its commits in here;
`HANDOFF.md`, "The archive", says where it is.

### Releases

- A release is a version that was published to the real Freenet. Its number is the date:
  `v2026.01.01`, and `v2026.01.01.2` for a second one on the same day.
- The user makes the tag, signed, on `master`. The agent writes its message: what changed
  for members, and the hash of each contract file.
- The number lives only in the tag. Leave `version` in the `Cargo.toml` files alone:
  changing it changes the built contracts, and so their addresses (tested).

## The code

- `contracts/`: the programs that run on Freenet, in Rust. One holds a thread, one the
  front page or a tag page, one the newest posts of a member, one what members think of each other's posts, and one the webUI. The one for files is not ours, and is in `client/`.
- `common/`: what the contracts share.
- `delegates/`: programs in a member's own Freenet node. `freechan-delegate` keeps one box there. It is small on purpose, and **must
  never change after its release**, or everyone's kept threads are forgotten. `skeletonkey-delegate` keeps them logged in. `delegates/built/` holds the
  built files: another one of the second logs everyone out. Replace either only when that is meant, with
  `tools/build.sh delegates delegates/built`.
- `client/`: what every client does in the same way: find the boxes of a board, read them,
  work out what to show, and send posts. It also has a small command line, to try it without a browser.
- `webui/`: the webUI, with Dioxus. It only shows things and takes input. Where it cannot avoid JavaScript,
  write TypeScript.
- `tools/`: the programs that run a board, each written when a session needs it.
  `docs/launch.md` says how to use them. `tools/test-board.sh` sets up a test board on a
  private network on this computer.
- `docs/design.md`: how the contracts work today, and why.
- `docs/keys.md`: the keys, signatures and certificates, which are those of OpenSSH.

The webUI is only one client; others, such as one for Emacs, will follow. So:

- A rule that must hold for everyone belongs in a contract, never only in a client.
- Nothing in a contract may grow without end. Whatever people can add to it has a limit.
- What every client must do in the same way, such as working out a name or a score, or the
  steps of sending a post, is written once, in Rust that all of them share.
- The webUI itself only shows things and takes input.

Comments are short and say only what the code cannot. They never refer to cards, documents
or decision numbers.

Any change to a contract's built file gives it a new address, and leaves the old posts
behind. Even a comment can do this, and so can updating a package. `rust-toolchain.toml`
pins the compiler for the same reason. `contracts/built/` holds the files that boards use: replace
them only when a move to new addresses is meant, with `tools/build.sh contracts contracts/built`. `docs/launch.md`
says how to move a board.

## Build and test

```
cargo test --target x86_64-unknown-linux-gnu    # Rust tests
tools/build.sh                                  # shows how to build what goes to other computers
```

The browser tests of the webUI read a test board, which they expect to have 90 threads:

```
export BOARD=~/<some folder>
tools/test-board.sh start ${BOARD} 90
cd webui/tests && npm install && npx playwright install chromium && npx playwright test
```

After a change to the webUI, `tools/test-board.sh page ${BOARD}` publishes it again. The tests of
writing add to the board, so before another full run, start a new one.

If `cargo make` is not installed, `Makefile.toml` holds the plain commands. Run long
builds with `nice -n 19`. On a small computer, such as a Raspberry Pi, also set
`CARGO_BUILD_JOBS=2`: building at full speed has frozen one before. Build and test on the
disk, in a folder under the home folder, never in `/tmp`, which is small.

The old tools and scripts were thrown away. Do not trust them or port them: write what we
need from scratch, and look things up in them at most. `HANDOFF.md` says where they are.
The test keys they use are public, so never use those for a real board.

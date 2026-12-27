# Handoff

Written on commit: d30aa78
Date: 27 December 2026
Branch: claude/launch-recipe

Sessions 1 to 8 are done, and session 9 is half done: the recipe and the tools for keys and for the
admin exist, but nothing is published. **Next: the rest of session 9, with the user**, as listed under
"What is left of session 9". This branch waits for the user to merge it.

## What we are doing

Finishing freechan with the user, one topic per session, in the order below. First a
trial board for friends on the real Freenet with throwaway keys (aim: 29 December),
then the launch with the real keys (aim: 1 January).

What freechan is: `docs/what-freechan-is.md`. How we work: `AGENTS.md`.

Outside this repository, on this computer:

- `~/freechan-private-notes.md`: what must not be public, with the state of our VPS and of the
  user's Raspberry Pi. Never copy it in here.
- `~/freechan-webui-work`: tools for tests. `. env.sh` sets the paths, `bin1` has Freenet 1.0.0 and
  its `fdev`, `t.sh` runs all Rust tests at once, `pw.sh` the browser tests, and `full.sh` makes a
  fresh board first.
- `~/freechan-node-work`: from session 8. The source of Freenet 1.0.0, the networks of 5 and of 14
  nodes (`t/five.sh`, `t/many.sh`), and a small program that posts (`t/post`). Can be deleted after
  the trial.
- `~/freechan-survey.md`, and its tests in `~/freechan-survey-work`: keep them until the faults are
  fixed. The cards (`t_...`) are the notes of Hermes, an earlier agent, in
  `watch/freenet-watch/kanban.db` there. Keep that file until the launch.
- `~/freechan-programs`: the finished programs, built from this branch, for the user to try.
- `~/freechan-rehearsal/network`: a private network of two nodes with a small board, running, for
  that rehearsal. `tools/test-board.sh stop ~/freechan-rehearsal/network` stops it.
- `~/freechan-audit-work`: `cargo mutants` and its scripts. Can be deleted after the launch.

Freenet runs here as a user service that updates itself, connected to the real network on
port 7509. Never test on that node. Before a round of tests, copy `~/.local/bin/freenet` and `fdev`
into the test folder and use the copies, so that an update cannot change them halfway. Give every
test node its own `--ws-api-port`, or a restart of the service may stop it. `~/.cargo/bin/freenet`
is an older copy that riverjabber's tests use: leave it alone.

This computer has 8 processors and 16 GB of memory. Agents may use all of it.

The user is here most of the day until 1 January. Use that time to talk and decide.

## What session 9 did so far

`docs/launch.md` is the recipe for starting a board and running it. Two programs do the work:
`freechan-keys` runs in the user's offline qube, holds the keys and signs. `freechan-admin` runs
online without keys, writes requests, and sends what comes back signed. `qvm-copy` carries the files.

- `tools/build.sh` builds the contracts, the webUI and the programs. Tested: the same files from two
  folders with two cargo folders. Not tested: two different computers. What changed the files was only
  the place where cargo keeps downloaded packages, in the home folder: the compiler writes it into
  the program, for error messages. Now it writes `/cargo` instead.
- `contracts/built` holds the contract files that boards use. They have not changed since.
- `fdev` is no longer needed for a board. The webUI still goes into Freenet's own unchanged contract
  for websites, kept in `tools/website-contract.wasm`, and we sign it ourselves.
- Tested on private networks: the whole recipe with an empty board, then a thread with a picture, a
  reply, and every action of the admin. A ban deleted exactly the 14 replies that it announced, and
  the other node agreed. All Rust tests pass, and all 44 browser tests pass, also after the last fixes.
- Not tested: the real network, a real offline qube with `qvm-copy`, and `freechan-annals` on the VPS
  or the Raspberry Pi.
- Two fresh reviews found 24 points together, five of them serious. The worst: a box without
  contents, which anyone can make, stopped every ban for good. All are fixed or explained, except the
  two below. Nobody has reviewed the fixes of the second review (`335cc2d`, `d30aa78`).
- Left alone: a ban does not look in a thread that the member only quoted, if no list has that thread.
  And `freechan-admin` remembers every thread it ever heard of, also invented ones, and Freenet
  searches a minute for each 32 of them (session 17).
- Known, and explained in `docs/launch.md`: "done" means that the own node has the change; the offline
  computer trusts programs that were built online, so compare them on a second computer before the
  launch; many false threads make a ban slow (session 17).

### What is left of session 9

1. The user tries the programs with their own offline qube on the private network, following
   `docs/launch.md` with throwaway keys, the folder `~/freechan-rehearsal/board`, and the node
   `127.0.0.1:7571`. For `tools/build.sh page`, first `. ~/freechan-webui-work/env.sh`. Read the board
   through port 7572. The same commands worked with the finished programs, without the second qube
   (tested). Give one step at a time. Then fix what turned out wrong.
2. Settle with the user, one question at a time: the name, the short name (it can never change), the
   tags, and how many SkeletonKeys. The motto is in the private notes.
3. Publish the trial on the real Freenet with `docs/launch.md`, with the user there and saying yes.
   Look at it through another node, but not through the Raspberry Pi.
4. The user installs `freechan-annals` on our VPS. The first lines of `tools/freechan-annals.service`
   say where each file goes. Give commands that show what they do.
5. **The comparison**, some days later. The Raspberry Pi runs Freenet without `freechan-annals`, to
   see whether it misses threads. Nobody may read the board through the Pi, because that would fetch
   what is missing. Take both lists at about the same time:

   ```
   # on the VPS
   journalctl -u freechan-annals -o cat --since "-25h" |
       grep -E '^(List|Thread|Profile|File) ' | sort -u > board
   # on the Pi
   fdev --port 7509 diagnostics | grep -oE '^\| [1-9A-HJ-NP-Za-km-z]{40,44} ' |
       tr -d '| ' | sort -u > node
   # what the Pi lacks
   grep -vFwf node board
   ```

   `freechan-annals` starts afresh once a day and then prints every box again, hence 25 hours. The
   list of the node says nothing about whether a copy is up to date. The two lists were compared on a
   private network (tested); `journalctl` was not. Before the launch, decide with the user whether
   the Pi gets `freechan-annals` too.

## What session 8 did

`freechan-annals` (`tools/src/bin/freechan-annals.rs`) follows every box of a board through the node beside it, so
that the node keeps them. `docs/design.md`, "Keeping the board", says why this is needed and what
its limits are. `tools/build.sh tools` builds it, and `tools/freechan-annals.service` starts it. It is not
installed anywhere yet, because there is no board yet.

- A node of Freenet 1.0.0 now runs all the time on our VPS and on the user's Raspberry Pi. Both
  update themselves and are connected to the real network.
- Tested on private networks: with 14 nodes and few connections, the node with `freechan-annals` had 10 of 10
  new threads with their replies and files. Four others had 1 to 5, and seven had none. `freechan-annals`
  survives a restart of its node, and a start before the node has a connection. All Rust tests and
  all 44 browser tests pass, and the built contracts have not changed.
- Not tested: `freechan-annals` on a real Raspberry Pi or on the real network, and longer than an hour. With
  its times shortened, the daily fresh start worked.
- A fresh review found six faults. All are fixed, except that a member can attach any number of
  files (session 17). Nobody has reviewed the fixes themselves (`e8a23d0`).
- Learned about Freenet 1.0.0. Read: it has no setting to keep a box for ever, and following lasts
  only while the program is connected. Tested: it takes 60 s to give up on a box that does not
  exist, and `MAX_HOSTING_DISK`, in bytes, sets how much disk it may use.
- To install Freenet as a system service under an account of its own: run the official `install.sh`
  as that account with `FREENET_NO_SERVICE=1`, then
  `sudo env SUDO_USER=<account> <its home>/.local/bin/freenet service install --system`. Put our own
  settings in a file in `freenet.service.d/`, because Freenet stops updating a service file that was
  edited by hand (read). This worked on the Raspberry Pi.

## What session 7 did

First the contracts, which now refuse forged copies, notes of members who never bought a key,
and notes of banned members. Then attachments, chosen names, the archive, and the form for
writing. `docs/design.md` describes all of it. The code is in `client/src/file.rs`, `send.rs` and
`list.rs`, and `webui/src/compose.rs`, `attachment.rs` and `preview.rs`.

- A fresh review of the second half found a build failure and six faults worth fixing. All are
  fixed. The worst: previews of 38 bytes that unfold into gigabytes, without a click.
- Tested on Freenet 1.0.0 with two nodes: 44 browser tests in Chromium. In Firefox a script posted
  a video, and the user looked around and posted a picture. Not tested: the real network, Safari,
  and whether a click on a `freenet:` link outside of the browser opens the file.
- Learned about Freenet 1.0.0, all tested: a change to a box that does not exist gives an error
  within milliseconds. Making a box that exists merges the two. A refused change gives a clear
  error. Changes sent quickly one after the other all arrive, so the old warning about 100 ms no
  longer holds. But the library stops when many are sent without reading the answers.
- Chromium cannot make AVIF pictures, and an encoder of our own took 2 to 7 s for one, so previews
  are WebP and members convert their files themselves.
- Browsers refuse sound until the first click on the page. Then a video under the mouse is silent.
- The webUI keeps opened files until the tab closes. 100 files of 4 MB took 450 MB of memory
  (measured), so this can stay.
- Measured before the archive existed: a node takes about 0.33 ms for each note that it checks, so
  1.3 s for the worst case of 4,000. Freenet stops a contract after 5 s. Not measured on a slow
  computer.
- `~/freechan-webui-work/mutate/run.py` removes one safety check at a time, to see
  whether the tests notice. It has not been run on the new code.
- Left alone: a picture of 4 MB can also unfold into a huge one. It loads only when someone points
  at it. A banned member who starts a thread is told that it worked, though no list shows it
  (session 12). A file for each post costs one box, and its preview another.

## What session 6 did

Every name now comes from the member's key, and the names contract is gone. In the webUI,
"Import ID" logs in with a SkeletonKey, pasted or from a file, and "Export ID" gives it back.
The code is in `client/src/name.rs`, `client/src/member.rs` and `webui/src/login.rs`. A fresh
review found six faults; all are fixed.

- The characters after the word come from the slow hash of the key, not from the key itself, so
  that copying a name stays slow. Since 26 December they are six, not four.
- Measured: a name takes 1 to 2 ms in Chromium. A thread with 500 different authors would
  take about a second.
- `UNWANTED` in `client/src/name.rs` lists rude words that names must not contain. The user has
  approved it. After the trial starts, any change renames members.
- The key stays only in the memory of the tab. A test checks that it is in nothing that is sent.
- For later: when a dialog closes, the keyboard starts again at the top of the page. A key
  copied from an email with `> ` before each line is refused with a misleading reason.
- Learned: Dioxus needs its feature `mounted` for `onmounted`, and is silent without it. A file
  button sends "cancel" too, not only Escape. A link to a file must be a `blob:` link, because
  browsers keep the address of a download, and a `data:` link would hold the key.

## What session 5 did

The new webUI can read a board: the front page, threads, images, links, and a box under the
mouse that shows an image in full size or the start of a quoted post. It is in `webui/`,
with the shared code in `client/` and a test board in `tools/`. The user decided to go on
with Dioxus. A fresh review found 17 faults; those that a client can fix are fixed, and the
others are listed under sessions 7 and 9.

- Measured in Chromium on a private network: the webUI is 0.25 MB packed. A page opens in 0.3
  to 0.4 s once the node has the board. A first visit with a round trip of 0.4 s and 1% loss
  took 7.4 s, and 9.8 s until the first image.
- Not tested: the real network, and how long a quoted post from another thread takes
  on a slow connection. If fetching those causes trouble, show only posts of the same thread
  (the user's fallback).
- `AGENTS.md` says how to run the browser tests. The threads made for them are listed at the top of
  `tools/src/bin/test-board.rs`. To prove a new browser test, run it on the old page too.
- Two nodes must not share a port. The script refuses a port that is taken.
- A page inside Freenet's wrapper: links need `data-freenet-no-intercept`, or a click closes the
  connection. The wrapper owns the address bar, and is told of each change. When it refuses a
  connection it says only "error". The library's own handler for that fails in a browser, so
  `client/src/node.rs` replaces it.

## What session 4 did

The old tests proved little: with 18 safety checks removed one at a time, they noticed two.
Tests then proved 20 faults in the threads and profiles, and a fresh review found more. All
are fixed, except those listed under sessions 6 and 7 below. The thread contract was
rewritten around one path for everything that arrives: check, add, settle
(`docs/design.md`, "Merging"). It is the example to follow for the other contracts. The
format of posts changed, so nothing in the old format is valid.

How to test a contract, as learned there:

- Use only what Freenet calls: `validate_state`, `update_state` and so on. Send each forged
  record alone, in a copy, and in a new box. Send honest records in an odd form too: out of
  order, with empty lists, or with rubbish after the end.
- Test merging with copies that really differ, and with three of them. At the end, no old
  copy alone may change the result. Test it at each limit too.
- `fdev verify-merge` runs Freenet's own check of merging on the built contract. It is only as
  good as the copies it gets. `FREECHAN_COPIES=<folder> cargo test -p freechan-thread-shard`
  writes such copies, and so do the tests of the front page and the profiles.
- `cargo mutants` breaks the code in many small ways and lists what no test notices. It does
  not delete whole checks, so do that by hand.

## The archive

The repository we used until 25 December 2026, with its whole history, is the archive. It
stays on the user's server under the name `freechan-old`. It must never become public:
never push to GitHub from a clone of it, and never add it as a remote here. Its files up to
session 2 are on `master` at `bca0192`; the older reports and browser tests are on
`private-records`. To look something up, clone it from the user's server into a folder
outside this repository:

```
git show bca0192:docs/decisions/0031-clearnet-mirror.md
git show origin/private-records:browser-tests/walk.py
git ls-tree -r --name-only origin/private-records
```

Never copy a file from it without checking it against the private notes first.

## How a fix reaches people

The user pictures a contract as a box with two compartments: the rules, and the contents.
Keep using that picture.

- **A bug in the webUI.** The webUI is the contents of its own box. We sign a new one with
  a higher version number, and it replaces the old one. The address stays (tested in the
  survey).
- **A bug in a contract's rules.** The box gets a new address, and the posts must be
  carried across. We still publish only one thing, a new webUI with the new rules inside.
  Members' webUIs make the new boxes and carry the posts. Session 10 builds this.

## Sessions, in order

We rewrite the webUI, the part of freechan that people see in their browser, from scratch
in Rust, with Dioxus. We do it together with the contracts: each session that changes a
contract also builds the part of the webUI that uses it. The old webUI in `web/` gets no
more work, not even fixes. Read it to learn what it did, but do not copy it. The archive has a
list of its differences from sofiechan, `docs/reference/sofiechan-ui-parity.md`. Remove `web/`
when the new webUI does everything it should, after session 11. The archive keeps it.

The webUI is one client among many, so what all clients need goes into shared Rust code.
The webUI, the admin tool, the program that writes the website (13) and a command-line
client (20) all use it.

The numbers changed on 25 December. Older notes may use the old ones.

Before the trial, except 7's ideas:

7. **Attachments, and posting.** Done; see above. Two ideas are left, both only possible before the
   launch:
   - A note takes about 830 bytes (measured), partly because keys and signatures are written as
     lists of numbers, and names of fields are repeated. Packing them tighter would make a first
     visit faster.
     The user was told in session 9 that both wait until after the trial, and did not object. So does
     building the cryptography for speed, which makes checking a fifth faster and the file 4% larger
     (measured).
   - The user's idea: could tag pages and profiles be one kind of contract? They share the notes and
     the steps. Fewer kinds means less to move, but kinds that share rules also move together.
8. **An always-on node.** Done; see above.
9. **Launch recipe and trial.** Half done; see "What is left of session 9" above.

Before the launch:

- **The keys, designed anew**, with OpenSSH (27 December; no number yet, and it must come before the
  launch, because it changes every address). The principle: rely on tools that others maintain, and
  use few of them. The trial, on 29 December, may still use the old keys.

  Decided by the user:
  - Admin, issuer and page stay three separate keys: ordinary Ed25519 SSH keys in a vault qube.
  - `freechan-admin` signs through `ssh-agent`, which the user's split-ssh passes on from the vault.
    Qubes asks before each use, but does not show what is signed. The user accepts that, and will run
    the real board from a qube of its own. `freechan-keys` goes away.
  - Posts, votes and everything that the admin signs carry OpenSSH signatures (`ssh-keygen -Y`), each
    kind with a namespace of its own. A box stores only the 64 bytes and rebuilds the rest.
  - The page key signs bare bytes, because Freenet's contract for websites wants that.

  Still to discuss, in this order: replacing a stolen issuer key without moving the board; what a
  member certificate says ("Amount" is a leftover); the form of the SkeletonKey; whether members make
  their own key and only have it stamped. For the SkeletonKey, the proposal is an OpenSSH private key
  with our certificate below it. Then a fresh agent looks for holes, before anything is built.

  Tested with OpenSSH 10.0 on this computer, not through split-ssh: an agent signs bare bytes exactly
  as our program does. An SSH signature cut down to its 64 bytes can be rebuilt, and `ssh-keygen -Y
  verify` accepts it. `ssh-keygen` and `ssh-add` accept a private key with a certificate of ours below
  it, but not above it. An SSH certificate has 299 bytes, ours about 200, and every post carries one.
  Not looked into: how much the format of SSH keys adds to the webUI.
10. **Moving a board to new contracts** without losing posts (card t_6fa5db9d), as River
    does it. Must be tested before the launch. Read in the source, not tested:
    - `freenet-migrate` has the list of old rules, the search of old addresses, and the
      small signed record described below. Its ready-made carrying step wants contents with
      the functions of `freenet-scaffold` (`ComposableState`). Those can be written once, on top
      of our three steps, for all contracts. Version 0.8 uses `freenet-stdlib` 0.12, as we do.
    - In River, see `common/legacy_room_contracts.toml`, and `generation_watch.rs` and
      `backward_probe.rs` in `ui/src/components/app/freenet_api/`.
    - Every client must do the carrying, so it belongs in the shared code. A member can
      safely carry a box only if its contract checks everything in it. All of them do so
      since session 7.
    - The old way, in the archive, is a script that the admin runs once. It would leave
      behind a reply sent to the old address afterwards. The old notes say it was
      rehearsed once.
    - A tab left open keeps posting to the old address. River's tabs watch a small signed
      record at a fixed address, and reload when it names newer rules. After that, the
      member's webUI looks in the old contract again. Our launch needs the same. Trial
      members can reload by hand the first time.
    - New rules must accept the old contents. What they no longer allow, they must skip,
      not refuse, or the whole thread stays behind.
    - The contract for files must never change: posts hold the address of their file, and are
      signed.
    - The archive lists all threads of a board, month by month, so it can say what to carry.
11. **Voting**, added to the trial board as our first real move. Search again for
    sofiechan's math, then get as close as we can, and offer the user alternatives.
    Hermes found parts of it but no full formula. The score is worked out by the client,
    in the shared code, so it can change later. What a vote records is in the contract and
    is hard to change, so settle it before the launch: today the voter, the target, for or
    against, and a time that the voter's own computer supplies. Every key can vote. The
    webUI: the vote buttons and the score.
    - Votes have no limit, and every one carries a signature to check. In a full thread, 10,000
      votes took nearly 5 s, and with 20,000 Freenet refused the thread (tested): 40 members who
      each vote on every post. Settle this first. Quotes have a limit for each member, but none
      in total.
12. **Keys and moderation, made simple.** Keys made in the member's browser and stamped
    blind, as Ghost Keys does (read in its README), but with our own stamp. This changes
    the key format, so settle the format before the launch even if the shop comes later.
    The issuer key cannot be withdrawn today: its certificate is in the settings of every
    box, so a stolen one could stamp keys until the board moves to new addresses.
    Losing a key loses years of reputation, so keeping a safe copy must be easy. Bans:
    a ban works only in the boxes that it was delivered to. A signed ban names no box, so it
    is valid in all of them, and since session 7 every box but the files can hold it. What is
    left of the plan, agreed with the user: every client takes the bans from the front page and
    delivers them to a box that lacks them.
    The webUI shows since when a member has their key, from the date in the credential. Keep that
    date, or something like it, when keys are stamped blind: it exposes a new false member.
13. **The read-only website**, for readers without Freenet. A small program writes each
    thread as plain HTML and CSS, without JavaScript, so it also works in Tor Browser at
    its strictest setting. It runs on our VPS, beside `freechan-annals`, which already
    sees every change and could write the pages. Discuss that with the user first. Then our web
    server must stop passing pages from the node; see the private notes.
14. **New posts appear by themselves**, without reopening the webUI. This is on by default,
    and a button turns it off and on.
15. **A freechan delegate for SkeletonKeys**, to stay logged in after a reload and keep
    posts that were not sent yet. Delegates do not need Freenet's Ghost Keys (read in
    the source; prove it on a local node first).
16. **Faster posting.** On the old webUI, a thread with an image took 7 s on a fast
    connection and 11 s on a slow one. Show the user's own post at once, show the
    progress of an upload, and make the sending itself faster. Retry when a node is busy
    (card t_1eb52c98).
17. **Flood protection** (card t_cf68f8af), without Ghost Keys. With false dates, one key can
    push up to 100 replies out of a full thread, and five keys can wipe it. With dates in the
    future, ten keys can empty the front page of everything else (tested). After a ban, someone
    must send the lost notes again. A lower limit for each member raises the price: with 50 notes
    each, it takes 40 keys. Ask the user.
    - From session 9: `freechan-admin` should find posts with dates in the future, to ban their
      members, and send the notes that were pushed out to the front page again.
    - One key can also attach thousands of files or false addresses, which `freechan-annals` then follows
      until the key is banned. A node keeps about 2,000 boxes up to date. A limit for each member is
      the likely answer. The user accepts this for the trial.
18. **Launch.** Final build, real keys, publish. This is a new board: it gets new
    addresses, the webUI's too, and trial posts do not come along.

After the launch:

19. **Selling keys for Monero.** The user's shop, a program of its own, checks a payment
    and hands out a key made in advance. It records which key went to which payment.
    Replace that with the keys of session 12. The user's idea, in the style of
    `freenet-bitcoin`: a separate address whose private view key is public, so anyone can
    check what came in, and nobody can spend it. ADR 0040 rejects a port for three
    reasons. This idea answers one (only the owner holds the view key) and worsens another
    (a permanent public record of income). The ADR also describes proof by the buyer's
    transaction key, which needs no view key. Compare the two. Open: how a payment is
    matched to its buyer, and what a public view key gives away for good.
20. **A client for Emacs.** The user wants to write `freechan.el`, to read, post and vote
    from Emacs. Give it a small command-line program, built on the shared client code,
    that prints JSON, as `riverctl` does for River. Emacs then needs no cryptography or
    Freenet protocol of its own. ADR 0007 is an earlier idea for reading in Emacs.

If time runs out, 15, 16 and 17 can follow the launch, but only once 10 works.

## Decided by the user

In session 9:

- All keys live in an offline qube, also the one for the webUI. `qvm-copy` carries the files.
- The admin's help against floods moves to session 17.
- The programs for keys and for the admin are prototypes: the user tries them, and then we fix them.
- Their names say what they belong to: `freechan-keys`, `freechan-admin`. The user suggested these
  two; `freechan-annals` followed the same pattern and was only announced to the user.
- Clearer words, to keep using: the *source* is the text we write; a *contract file* is the built
  rules; a *box* is a contract file with its settings and contents; a *list* is the front page, a tag
  page or a month of the archive; a *request* goes to the offline qube, and comes back as a *signed
  request*.

In session 8:

- Always-on nodes keep the whole board, with its attachments.
- Our VPS and the Raspberry Pi both run Freenet, and only the VPS runs `freechan-annals`. After a while we
  compare what each has. The read-only website will also be on the VPS.
- No bigger disk for the VPS now. How the website gets its pages waits for session 13.
- Commands for the user to run say what they did, for example `cp --verbose`, where that helps.

On 26 December, in session 7:

- Every number that we choose is noted in one place: `docs/design.md`, "Magic numbers".
- The list of rude words is good as it is.
- Six characters follow the word in a generated name, not four.
- A generated name has a dot in it: `qaanguuthroth.c1597a`. A chosen name has 1 to 24 characters,
  only `a` to `z` and `_`, in any place. It need not be unique, and each post keeps the name that
  it was written with. The generated name always shows next to it.
- One file for each post: AVIF, still or moving, or WebM with AV1 and Opus, at most 4 MB. Members
  convert their files themselves, and see to hidden data such as places. Only clients check this.
- We use the contract of freenet-git for files, unchanged, because it names nobody and gives direct
  links. The link stands above every attachment.
- Previews never move. A picture or video plays in full size only under the mouse or after a click.
  A post without a good preview shows the link instead.
- The archive has a page for each month, and its link stands at the top, next to "Import ID". No
  thread fades away. A banned member's thread stays there if somebody else replied.
- The button that makes an opened file small says "contract".
- Against a flood with false dates, the admin watches the board and bans the keys. So the admin
  tool (now in session 17) must make it easy to see posts with dates in the future, to ban their members, and
  to send the notes that were pushed out to the front page again.

In session 6:

- Every member has a name, because names make the board human. It is worked out from the key,
  and four characters of the key always follow it: `cthuulkhan-7f3a`.
- The generator becomes much richer, in the same Turko-Mongol and Lovecraftian flavour. Working
  out a name is slow on purpose, so that nobody can hunt for a key with someone else's name.
  After the trial starts, a change to it would rename everyone.
- The names contract goes: such a name needs no record. Every key can vote.
- Logging in and keeping a safe copy work like "Import ID" and "Export ID" in River. For now,
  closing the tab logs out; session 15 changes that.
- While the user is away: session 6, and after it, on a branch of its own, the part of session
  7 that is decided: the front page's contract refuses forged copies, false notes, and notes of
  banned members. Attachments and the look of posting wait for the user.

In session 5:

- Go on with Dioxus.
- The motto of the board stands at the bottom of every page, and "freechan" there links to the
  source on GitHub.
- An image shows in full size under the mouse, on every page, and a link to a post shows the
  start of that post, with its image, also from another thread.
- A link holds the whole thread ID and the first 16 characters of the post ID. The page
  still shows 8. With 8 in the link, this computer could make a post with the same link in
  about 3 minutes (measured), and a link had to look up its thread on the front page.
- The look: as close to sofiechan as we can, starting from the live site and not from the
  old stylesheet, whose differences were partly mistakes. New ideas are welcome later.
- What differs from sofiechan: our logo (important), tags written as `/ general / craft /`,
  "12 posts" with the first post counted, a list of all tags below the threads, a slightly
  darker grey, and no sign for "connected", only for a lost connection.
- Until voting works, the front page shows the two newest replies of each thread. After
  that, the best and the newest, as sofiechan does.
- "+ new thread" shows only when logged in. "Get SkeletonKey" waits for the shop.
- The page links are the word "freechan" in large thin letters, with an "e" for each page.

In session 4:

- A ban removes everything that the member wrote, in every thread, except the first posts of
  threads they started. Simple is worth the loss of their good replies. Hiding a single post
  stays, for smaller offences.
- Votes on removed posts go too, and so do the member's own votes and quotes. Answers by
  others stay, and their links lead to "Post not found".
- A thread holds 500 posts, as before, and at most 100 replies by one member. Someone who
  needs more starts a new thread and links to the old one.

In session 3:

- The old tools were written by a weaker AI. Throw them away and write what we need from
  scratch.
- The layout: main folders stay, new tools go in `tools/`, and `web/` stays until the new
  webUI replaces it.
- The logo with the three rings may be public.
- The licence is the GPL, version 3. The user has no strong preference between free
  licences.

In session 2:

- Voting comes after the trial, and is our first real move.
- The website comes after the trial. Members of the trial need Freenet anyway.
- We carry posts across the way River does.
- Keeping the admin's own keys safe is the admin's concern. freechan does not deal with
  their loss or theft.
- Use existing tools where they fit, such as Freenet's own website contract.

In session 1:

- Anyone who pays gets a key, without an invitation. A price of about 5 dollars keeps most
  disruptors out. The user can stop issuing keys or raise the price.
- For the trial, the user hands keys to friends.
- Every key can vote.
- The website is read-only, in plain HTML and CSS, without JavaScript.
- The webUI is rewritten from scratch in Dioxus, along with the work on the contracts.
  The old webUI is not carried along. Where JavaScript cannot be avoided, use
  TypeScript.
- The webUI is one client among many. The user plans one for Emacs.
- A ban must be a proper ban: the contracts refuse both posts and votes from a banned key,
  everywhere on the board (session 12).
- 29 December is an aim, not a deadline. Do the work well, and see when it is ready.
- Voting should come as close to sofiechan's as we can get. Alternatives are welcome.
- How keys are made was left to the agent, for now. The choice: in the member's browser,
  stamped blind.

Before that:

- The faults in sessions 5, 6, 7 and 9 get fixed, one at a time.
- No custom names. (Changed on 26 December.)
- The admin of a board controls who gets an identity. No dependence on Ghost Keys,
  which only Freenet issues.
- The public repository starts with a new history. The old one stays on the user's server.
- GitHub becomes the public repository; the user pushes there. This clone keeps only
  the user's own server as its remote.
- The user alone holds the keys and moderates. The real keys stay offline, and no
  agent sees them.
- The smaller problems are acceptable for the trial, but not for the launch.
- Publishing to the real Freenet is agreed in principle once the fixes pass their tests.
  The user must still be there and say yes.

## Questions for the user

- Session 12: between the launch and session 19, does the old shop sell keys, or do you
  hand them out?

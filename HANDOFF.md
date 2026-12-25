# Handoff

Written on commit: 9926de8
Date: 2026-12-25
Branch: `claude/test-audit`, merged into `master`

Sessions 1 to 4 are done. **Next: session 5, the webUI for reading.**

## What we are doing

Finishing freechan with the user, one topic per session, in the order below. First a
trial board for friends on the real Freenet with throwaway keys (aim: 29 December),
then the launch with the real keys (aim: 1 January).

What freechan is: `docs/what-freechan-is.md`. How we work: `AGENTS.md`.

The survey of 24 December is in `~/freechan-survey.md`, its tests in
`~/freechan-survey-work` (outside this repository; keep them until the fixes are done).
For browser tests, use what the survey left there: Chromium with Playwright, and helpers,
in `browser/` (set `PLAYWRIGHT_BROWSERS_PATH` to its `browsers` folder), and `bin/fdev`.
`cargo make` is installed.

Freenet runs here as a user service that updates itself, connected to the real network on
port 7509: `systemctl --user start freenet.service`, or `stop`. Never test on that node.
Before a round of tests, copy `~/.local/bin/freenet` and `fdev` into the test folder and
use the copies, so that an update cannot change them halfway. Give every test node its own
`--ws-api-port`, or a restart of the service may stop it. `~/.cargo/bin/freenet` is an
older copy that riverjabber's tests use: leave it alone.

What must not be public is in `~/freechan-private-notes.md`; never copy it in here. Its
"session 9", about our VPS, is now sessions 8 and 13.

Hermes is an earlier agent, now paused. The cards (`t_...`) are its notes, in
`~/freechan-survey-work/watch/freenet-watch/kanban.db`. Keep that file until the launch.

From its next restart, this computer has 8 processors and 16 GB of memory (check with
`nproc`). Agents may use all of it.

The user is here most of the day until 1 January. Use that time to talk and decide.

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
  writes such copies. They hold no votes, because the checker lacks the names; after
  session 6 they can. The samples that the tests of the other contracts write to
  `/tmp/wp3-corpus` prove nothing, because each only adds to the one before. Replace them.
- `cargo mutants` breaks the code in many small ways and lists what no test notices. It does
  not delete whole checks, so do that by hand. It and the scripts are in
  `~/freechan-audit-work`, which can be deleted after the launch. The old tests missed 65 of
  129 such breaks in the front page, 43 of 81 in the profiles, 20 of 49 in the images and 12
  of 36 in the names. Look at these when a session changes that contract.

`freenet-scaffold` has tests for merging too, but only for contracts built with it. Whether
to build ours with it is open; see session 7.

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
more work, not even fixes.

The webUI is one client among many, so what all clients need goes into shared Rust code.
The webUI, the admin tool, the program that writes the website (13) and a command-line
client (20) all use it.

The numbers changed on 25 December. Older notes may use the old ones.

Before the trial:

5. **The webUI: reading.** Start the new webUI: open a board, its front page and a thread,
   with images. Try it first with the front page alone, inside Freenet's page wrapper, as
   River, Delta and Freenet Mail do it. Measure its size and how fast it opens, then
   decide with the user whether to go on.
   - **So far:** `client/` reads a front page, `tools/test-board.sh` sets up a test board,
     and `webui/` shows the front page in Freenet's wrapper, with images. Measured in
     Chromium, on a private network: the webUI is 0.2 MB packed. A page opens in 0.3 to
     0.4 s once the node has the board. A first visit with a round trip of 0.4 s and 1% loss
     took 7.4 s, and 9.8 s until the first image. **The user decides whether to go on.**
     Links, threads, reconnecting and the browser tests come after that.
   - Start the shared client code first: connect to Freenet, read a board and a thread.
     Try it from the command line, then put the webUI on top. Use the definitions in
     `common/`; the old webUI repeats some of them by hand.
   - Write browser tests for the new webUI as it grows, which see only what a member sees.
     The survey's helpers and the old browser tests on `private-records` may hold ideas.
   - A thread gives no error when it leaves a post out (banned, closed, full, or over the
     limit for one member). The shared code must read the thread again and say why.
   - A link to a post that is gone shows "Post not found".
   - Two faults of the old webUI to avoid, each with a test: a click on a link inside
     freechan closes its connection in the wrapper, and the webUI never reconnects.
   - Links name a thread or post by its ID, never by a contract address, so that they
     survive a move. The old webUI does this too (`#/p/...`), but with only the first 8
     characters of the ID, which two posts can share. Decide whether that is enough.
   - Text from posts must never run as code. Test it.
   - Keep the look, which follows sofiechan: `web/src/styles.css`.
   - Write one simple command that sets up a test board, and the part of the key tool that
     it needs. Nothing in this repository can do either today.
   - What the old admin tool had learned about Freenet's node (from its comments, not
     tested): a Rust client must ask for the encoding `native` when it connects; changes to
     one box sent within 100 ms of each other are dropped without a word; and a refused
     change may give no clear answer, so read the box again to be sure.
   - Read the old webUI to learn what it did, but do not copy it. The archive has a list of
     its differences from sofiechan, `docs/reference/sofiechan-ui-parity.md`. Remove `web/`
     when the new webUI does everything it should, after session 11. The archive keeps it.
6. **Names, and logging in.** Remove custom names: today, two claims of one name at the
   same moment split the board for good. Every name comes from the person's key. Make
   the Turko-Mongol and Lovecraftian generator richer (`web/src/v2/anonname.ts`). Decide
   what happens when two keys give the same name: members keep a name for years and
   build a reputation on it, so two of them must never be mistaken for each other. The
   webUI: log in with a key, and show names.
   - See whether the names contract can go altogether: a name worked out from the key
     needs no record. Discuss it with the user. The thread and profile contracts have its
     address in their settings, so today a fix to it moves every thread as well. No
     contract should hold the address of one whose rules may change.
   - `check_vote_claim` in the profile contract, and `check_names` in the thread contract,
     refuse votes from a key without a claimed name. They go with the names, and so does
     the code that reads the names, which both contracts repeat.
   - A new box accepts a vote from a member without a name, and other copies then refuse the
     whole copy (tested in the review). This should go away with the names. Check that it did.
   - The rest of the voting waits for 11.
7. **The front page, and posting.** Give the front page, tag pages and profiles the same
   three steps as the thread. Copies compare a short summary to see whether they
   differ. On the front page it misses a note that is not newer than the thread's last
   activity, and on tag pages it misses every note (both tested). A node that lacks such a
   note never catches up. River leaves this work to `freenet-scaffold`; ours is written by
   hand. Before fixing it by hand, see whether that package fits. The webUI: threads,
   replies, images and tags.
   - The front page and tag pages check signatures on single changes, but not when they
     receive a whole copy (`validate_state` and `merge_peer` in the index contract).
     Anyone could send a false copy that bans members for good, changes the tags (both
     tested) or adds false threads. Write a test that proves it, then fix it here, before
     the trial. The bans and tags are stored without the admin's signature, so what is
     stored has to change too.
   - A ban must also remove the member's notes here, as it does in a thread (decided).
   - A member can sign one note both as a thread and as a reply. At the limit of notes, copies
     of their own profile could then go round in a circle (read in the source, not tested).
   - A first post names no thread, and a reply names its own (`SigningBodyV2::thread_id`).
     `verify_op_evidence` should use this.
   - Notes carry no credential, only a signature. A new thread brings one
     inside its first post, but the front page and tag pages do not check it. So a key
     that nobody bought can put threads and notes there (read in the source, not tested).
     Nor does the front page check that a new thread's first post belongs to that thread.
   - A thread accepts a title of 256 bytes and 8 tags, but the front page only 128 bytes
     and 5 tags. Such a thread would exist and never be listed. Use one limit for both.
   - The front page of a board with 500 threads and 6,000 replies is 3.45 MB (measured), and
     every change of it that a node cannot send as a small one sends all of it. A note takes
     about 530 bytes, partly because keys and signatures are written as lists of numbers.
     The front page needs only the newest notes of each thread, and a count.
   - The user's idea: could tag pages and profiles be one kind of contract? Both hold the
     same signed notes (`PostNotice`). Profiles take notes only from their own member, and
     also hold votes about that member. Fewer kinds means less to move, but kinds that
     share rules also move together.
8. **An always-on node**, so that the board stays up when the members' computers are off.
   Update Freenet on our VPS, and decide whether it is that node. The node's own ports
   stay closed to the web. Details are in the private notes. The user works on the
   server; agents have no access.
9. **Launch recipe and trial.** Fresh keys, a build that gives the same files in any
   folder, frozen contract files, a safe publishing order (card t_593603f7). Then
   publish the trial, without voting.
   - A built contract holds the path of the home folder where it was built (tested with
     `strings`). It changes the address, and tells the world the name of the user account.
   - This needs the tools for keys and for the admin: tags, bans, hiding, closing. Write
     them on the shared client code. Good habits of the old one: it only showed what it
     would do unless told to send, checked the result afterwards, and refused a key file
     that others could read. Before a ban, the tool must show what will disappear and ask:
     a ban deletes, and cannot be undone. Closing a thread signs the list of replies to
     keep, so the tool must read the thread first, and show that list.
   - Publish the webUI with `fdev website`, which brings its own contract file. Keep our
     own copy and pass it with `--contract-wasm`: if a later `fdev` brings another file,
     our address would change. The file has not changed since it was added on 11 April
     (read in Freenet's Git history). `fdev website init` always prints the address for
     its own file, so take the address from the publish step.

Before the launch:

10. **Moving a board to new contracts** without losing posts (card t_6fa5db9d), as River
    does it. Must be tested before the launch. Read in the source, not tested:
    - `freenet-migrate` has the list of old rules, the search of old addresses, and the
      small signed record described below. Its ready-made carrying step needs contents
      built on `freenet-scaffold`, so what session 7 decides matters here. It also uses a
      newer `freenet-stdlib` than our contracts do; updating theirs changes their addresses.
    - In River, see `common/legacy_room_contracts.toml`, and `generation_watch.rs` and
      `backward_probe.rs` in `ui/src/components/app/freenet_api/`.
    - Every client must do the carrying, so it belongs in the shared code. A member can
      safely carry a box only if its contract checks everything in it. The thread contract
      does so since session 4, the front page and the tag pages (session 7) not yet.
    - The old way, in the archive, is a script that the admin runs once. It would leave
      behind a reply sent to the old address afterwards. The old notes say it was
      rehearsed once.
    - A tab left open keeps posting to the old address. River's tabs watch a small signed
      record at a fixed address, and reload when it names newer rules. After that, the
      member's webUI looks in the old contract again. Our launch needs the same. Trial
      members can reload by hand the first time.
    - New rules must accept the old contents. What they no longer allow, they must skip,
      not refuse, or the whole thread stays behind.
    - The image contract must never change: posts hold the address of their image, and are
      signed.
11. **Voting**, added to the trial board as our first real move. Search again for
    sofiechan's math, then get as close as we can, and offer the user alternatives.
    Hermes found parts of it but no full formula. The score is worked out by the client,
    in the shared code, so it can change later. What a vote records is in the contract and
    is hard to change, so settle it before the launch: today the voter, the target, for or
    against, and a time that the voter's own computer supplies. Every key can vote. The
    webUI: the vote buttons and the score.
12. **Keys and moderation, made simple.** Keys made in the member's browser and stamped
    blind, as Ghost Keys does (read in its README), but with our own stamp. This changes
    the key format, so settle the format before the launch even if the shop comes later.
    The issuer key cannot be withdrawn today: its certificate is in the settings of every
    box, so a stolen one could stamp keys until the board moves to new addresses.
    Losing a key loses years of reputation, so keeping a safe copy must be easy. Bans:
    today a ban works only in the threads that it was delivered to. A signed ban names no
    thread, so it is valid in all of them. The plan, agreed with the user: the front page
    keeps the signed bans, and every client delivers them to a thread that lacks them. Tag
    pages and profiles need them too. This changes contracts, so do it before the launch.
13. **The read-only website**, for readers without Freenet. A small program writes each
    thread as plain HTML and CSS, without JavaScript, so it also works in Tor Browser at
    its strictest setting. It runs on our VPS; see session 8.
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
    push up to 100 replies out of a full thread, and five keys can wipe it.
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

In session 5:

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
- The page links spelled `fr-e-e-chan` look lame as they are, but may stay if we make them
  look good.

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
- No custom names.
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

- Session 6: can the names contract go altogether?
- Session 12: between the launch and session 19, does the old shop sell keys, or do you
  hand them out?

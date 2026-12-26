# Handoff

Written on commit: 9889670
Date: 26 December 2026
Branch: claude/custom-names

Sessions 1 to 6 are done, and the part of session 7 that needed no decisions: the contracts.
**Next: the rest of session 7, attachments and posting.** Everything
before it is merged.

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

## What session 7 did so far

The front page, tag pages and profiles now refuse forged copies, notes of members who never
bought a key, and notes of banned members. `docs/design.md` describes the result ("Posts and
notes", "Merging", "Limits").

- **A note is the signed post without its text.** The author signs a hash of the text together
  with all the rest. One record so replaced seven, and a false note or a false "referenced by"
  is no longer possible.
- The three steps of the thread contract are written once, in `common/src/v2/contents.rs`, and
  all three contracts use them. So `freenet-scaffold` is not used: it asks each part of the
  contents for the same work in four functions of its own, and leaves the limits and bans to us
  (read in the source).
- `tools/src/lib.rs` makes every signed record: posts, votes, bans, hidden posts, closings,
  the list of tags. The admin tool can use it. `tools/src/testing.rs` holds what the tests of
  the contracts share. `TestBox::refuses` sends a forgery alone, in a copy and in a new box.
- Measured on this computer: one node takes about 0.33 ms for each note that it checks, so 0.7 s
  for a full page of 2,000 and 1.3 s for the worst case of 4,000. Storing a page on a node with a
  neighbour takes three to four times as long. Freenet stops a contract after 5 s. Not measured
  on a slow computer. Building the cryptography for speed gains a fifth, and for 64 bits it is
  twice as slow.
- A fresh review found nothing that can be forged, and no copies that go in a circle, in 12,000
  random rounds for each contract. What it found and could be fixed is fixed. The rest is
  listed under sessions 7, 11 and 17.
- To check that the tests notice, `~/freechan-webui-work/mutate/run.py` removes one safety check
  at a time.

## What session 6 did

Every name now comes from the member's key, and the names contract is gone. In the webUI,
"Import ID" logs in with a SkeletonKey, pasted or from a file, and "Export ID" gives it back.
The code is in `client/src/name.rs`, `client/src/member.rs` and `webui/src/login.rs`. A fresh
review found six faults; all are fixed.

- The four characters after the word come from the slow hash of the key, not from the key
  itself. Finding a key with the same name is then 65,536 times harder. The user asked for
  "four characters of the key", so tell them.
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
- Not tested: Firefox, the real network, and how long a quoted post from another thread takes
  on a slow connection. If fetching those causes trouble, show only posts of the same thread
  (the user's fallback).
- `AGENTS.md` says how to run the browser tests. The threads made for them are listed at the top of
  `tools/src/bin/test-board.rs`. To prove a new browser test, run it on the old page too.
- Two nodes must not share a port. The script refuses a port that is taken.
- `~/freechan-webui-work` (outside this repository) holds the tools: `. env.sh` sets the
  paths to `wasm-bindgen`, to copies of the node and `fdev`, and to the browser. A test
  board may still run in its folder `net11`; stop it with `tools/test-board.sh stop`.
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
  not delete whole checks, so do that by hand. It and the scripts are in
  `~/freechan-audit-work`, which can be deleted after the launch. The old tests missed 20 of 49
  such breaks in the images. Look at these when a session changes that contract.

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

Before the trial:

7. **Attachments, and posting.** The contracts of this session are done; see above. The webUI:
   threads, replies, images and tags.
   - **Discuss attachments with the user first.** Today a post holds one picture, an AVIF file of
     at most 4 MB, and the contract is the one from before, with better comments. Open: other
     kinds of files, such as video or moving pictures, several in one post, a limit on size, a
     small version for slow connections, and hidden data such as a place in a photo. Posts hold
     the address of their picture, so this must be settled before the launch. The old tests
     missed 20 of 49 breaks in this contract.
   - **Custom names** (the user's wish of 26 December). A member may choose a name, shown as
     `ofansifkapital (grailkemsuren-4990)`. The generated name stays, as the default and as the
     proof. Everything that a program does goes by the key; the custom name is only decoration.
     Claude's plan, not designed in detail or tested, so go through it with the user:
     - The custom name is an optional field of the signed post (`Head`). Then nobody can forge
       it, every note carries it, and no other box must be read to show it. A new name counts
       from the next post on. This changes the format of posts, so do it in this session, along
       with attachments. The contract limits its length and refuses invisible characters.
     - Custom names need not be unique, so two members cannot fight over one, as they could in
       the old names contract. The admin will ask members not to take a name that is in use. The
       webUI can warn of two members with one name only if both are among the posts that it has
       read.
     - Decided: the generated name always shows, small and grey.
     - The generated name is random enough (400,000 names made, none alike; the rest calculated
       from how often words were alike). The chance that any two members share a whole name is 1
       in 7,600 with 10,000 members, and 1.3% with 100,000. To copy one on purpose takes about 38
       years of one processor, so two weeks with a thousand. Six characters after the dash instead
       of four would make both 256 times better. Asked, not answered yet; it must be decided
       before the trial.
     - Four characters alone cannot protect a chosen name: one processor finds a key with the
       same four in about a minute (calculated). The whole generated name takes years.
     - Decided: a box under the mouse on a name shows the generated name, and since when the member
       has the key. The issuer signs that date in the credential, so a new false member cannot
       hide being new. Session 12 must keep that date, or something like it, when keys are
       stamped blind. `webui/src/hover.rs` already shows such boxes for posts.
     - Then change "Nobody chooses a name" in `docs/what-freechan-is.md`.
   - **Ask the user how older threads should be found.** The front page and the tag pages list
     only the threads among the 2,000 newest notes. An older thread is still there, but only
     whoever has its link finds it. For the same reason the front page counts too few posts in
     a long thread whose oldest notes have gone. Moving a board (10) needs a list of all threads
     too.
     Claude suggested an archive with one page for each month, which lists the threads started in
     that month. The user has not answered yet. Nothing of it is designed or tested.
   - When a thread leaves out a post that was sent (banned, closed, full, or over the limit for
     one member), it gives no error. The shared code must read the thread again and say why.
   - From the comments of the old admin tool, not tested: changes to one box sent within 100 ms
     of each other are dropped without a word, and a refused change may give no clear answer, so
     read the box again to be sure.
   - Send a reply to the front page and the tag pages together with the note of its thread, in one
     delivery, or a reply to an old thread is lost (tested; `docs/design.md`, "Sending a post").
   - Make the tags links to their pages.
   - The webUI keeps every thread and picture that was opened until the tab closes. Measure
     whether that matters.
   - A note takes about 830 bytes (measured), partly because keys and signatures are written as
     lists of numbers, and names of fields are repeated. Packing them tighter would make a first
     visit faster. It changes the format, so do it before the launch or not at all.
   - The user's idea: could tag pages and profiles be one kind of contract? They now share the
     notes and the steps. Fewer kinds means less to move, but kinds that share rules also move
     together.
8. **An always-on node**, so that the board stays up when the members' computers are off.
   Update Freenet on our VPS, and decide whether it is that node. The node's own ports
   stay closed to the web. Details are in the private notes. The user works on the
   server; agents have no access.
9. **Launch recipe and trial.** Fresh keys, a build that gives the same files in any
   folder, frozen contract files, a safe publishing order (card t_593603f7). Then
   publish the trial, without voting.
   - A built contract holds the path of the home folder where it was built (tested with
     `strings`). It changes the address, and tells the world the name of the user account.
     The built webUI holds such paths too (tested).
   - The contracts are built to be small. Building the cryptography for speed, as Freenet's guide
     advises, makes checking a fifth faster and the file 4% larger (measured). This changes the
     addresses, so decide it before the launch.
   - The motto is a setting of the board. The user's is in the private notes.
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
    - The image contract must never change: posts hold the address of their image, and are
      signed.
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
    is valid in all of them, and since session 7 every box but the images can hold it. What is
    left of the plan, agreed with the user: every client takes the bans from the front page and
    delivers them to a box that lacks them.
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
    push up to 100 replies out of a full thread, and five keys can wipe it. With dates in the
    future, ten keys can empty the front page of everything else (tested). After a ban, someone
    must send the lost notes again. A lower limit for each member raises the price: with 50 notes
    each, it takes 40 keys. Ask the user.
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

On 26 December:

- The list of rude words is good as it is.
- Members may choose a custom name, shown together with the generated one; see session 7.
- Against a flood with false dates, the admin watches the board and bans the keys. So the admin
  tool (9) must make it easy to see posts with dates in the future, to ban their members, and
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

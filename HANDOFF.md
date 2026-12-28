# Handoff

Written on commit: f35c9be
Date: 28 December 2026
Branch: claude/handoff-voting, which has only this file. All earlier work is merged.

Sessions 1 to 10 and 14 are done, except what stands under "The night of 27 December". Voting (11) and the delegate (15)
are decided, but not built.

**Next: build voting.** In this order:

1. Start a fresh agent in the background that reviews `ff6a85d`, `ec0be11` and `2b74fb7`, the repairs of 28 December. This must be
   done before testchan goes to the real Freenet.
2. Read `docs/voting.md`. One thing in it is still open: **the formula** for how much a member's vote weighs. Show the user two
   or three with small examples, and let them choose, before any code.
3. Then the contracts, with tests, and then the webUI. Do not replace `contracts/built/` for this before testchan is
   published: testchan starts with the contracts that are there now, and voting comes to it as its first real move.

**On 29 December: testchan, the trial board, on the real Freenet** (step 3 of "The trial"), with the user there and saying yes.
It does not wait for voting. After voting come the session on limits and then the delegate.

What freechan is: `docs/what-freechan-is.md`. How we work: `AGENTS.md`. We finish it with the user, one topic
per session, in the order below. First a trial board for friends with throwaway keys, then the launch with
the real keys (aim: 1 January).

## Questions for the user

One at a time, before the launch. The first two change the addresses, so they are cheap now.

1. **How many notes may a page hold?** Freenet stops a check after 5 s. A full front page takes 1.3 s with few
   authors, and 3.0 s when all 4,000 notes have different ones (measured here, on a Core Ultra 7 155H). The
   user finds 3.0 s fast enough, and says that their Raspberry Pi is not the computer to design for: think of
   a Raspberry Pi 5 at least. So the limit stays for the trial. But a Pi 5 is slower than this computer too, so
   measure on a Pi during the trial, and then ask once more. Building the cryptography for speed makes a
   check a fifth faster. A thief of an issuer key could make so many authors on purpose.
2. **What else can grow without end?** The user's principle, now in `AGENTS.md`: whatever people can add to a contract has
   a limit. A session of its own, after voting. Known cases: quotes in a thread (a limit for each author, none for all), and the
   files that a member can attach. Session 17 belongs to it.

## Decided on 28 December

- **Voting:** `docs/voting.md`. One ballot for each member and thread, one reputation box for the whole board, so that votes of
  well-liked members weigh more, and buttons as on sofiechan. It comes to testchan as its first real move.
- **Staying logged in:** `docs/delegate.md`. `freechan-delegate` keeps the SkeletonKey and signs, nothing else.
- **Folders:** everything about running boards is in `~/freechan-admin`, so that one copy is a whole backup: `docs/launch.md`.
- **Several issuers** at once, for a bot of the user: `docs/keys.md`, "More than one issuer".
- **Where Freenet's own apps have a way of doing something, follow it**, judging case by case.
- "Live: on" stays as it is. If the moving front page annoys people, they turn it off.

## The night of 27 December

The user went to sleep after approving this work. Everything was tested on private networks with Freenet 1.0.0
only. Nothing went to the real Freenet.

**Tags.** `freechan-admin tags` adds, `remove-tag` removes one. Both start from the newest list, on Freenet or in
`<board>/sent`, so a node that finds nothing cannot make them forget a tag.

**Moving a board** (session 10). `docs/design.md`, "Moving to new contracts", says how it works, and `docs/launch.md`
how to do it. No built contract changed, but `board.json` has a new format, so a board made with older programs
needs a new one. Only the trial of 27 December had one, and it was deleted.

- Tested: boards that moved up to seven times, with contract files that differ but have the same rules. The front page
  and every thread that the tests opened came along, also a late reply from an old page. The admin's commands and `freechan-annals` work on such a board.
- Tested too: one move of 30 threads to rules that really differ, with a new field and a lower limit. See `docs/design.md`.
- Tested in Chromium with a really hidden tab: it saw the new version, but did not load it, because browsers wake such a page
  only once a minute. Fixed: it now loads it within two minutes or so. A browser test slows a page in the same way.
- Not tested: the real network; a browser that kept an old file for days; a move in Firefox.
- Freenet takes 60 s to give up on a box that does not exist. So on the real network, the first reader after a move
  sees the old posts at once, but carries them only after a minute. A ban soon after a move can take half an hour
  with 500 threads (calculated), but it reaches the front page first. `freechan-annals` searches again and again for
  threads that nobody has opened since, and with thousands of them some would wait for a day. Measure this with the
  trial board's first move.
- Known and left alone, both small: a stranger can copy only the tags into a new front page, and until somebody opens
  that page in the webUI, other clients do not see older bans. The same if a front page from a move in between has bans but no tags. And a page can send the same missing box twice.

**New posts appear by themselves** (session 14). On by default, for the page that is open. "Live: on" in the header turns
it off and on. A new tab starts with it on, because Freenet lets a page keep nothing. The user tried it in Firefox on 28 December:
new threads and replies came by themselves, and what they were typing stayed as it was. It does not bother them.

Four fresh reviews found 9, 6, 3 and 5 points. The fourth, on 28 December, found that missing files held up `freechan-annals`, by
minutes with 500 of them. That is repaired, with its points 2 and 5. Nobody has reviewed these repairs; they have tests, and a
simulation of a whole day. Left alone, both small: the first thread opened after a move is carried about a minute later than
it could be, and a tab in the background waits longer if the computer's clock is set back.

All 51 browser tests and all Rust tests pass. The front page now moves while somebody looks at it, so a browser
test must find its thread by title or in the archive, and not by its place.

Work folders of that night: `~/freechan-night`. `go.sh <name>` there makes a fresh board from a copy of the code
and runs all browser tests on it. Can be deleted after the trial.

## The new keys, as built

`docs/keys.md` says how they work, `docs/design.md` where they are, `docs/launch.md` how to use them.

- The webUI is in a contract of our own, `contracts/freechan-page`, and not in Freenet's. The user chose this,
  because OpenSSH's agent signs at most 256 KB (tested), and our webUI has 480 KB. **It can never change after
  the launch.**
- A member signs the board, the approval of their issuer, their whole certificate and the post. Approval and
  certificate were not in the plan: reviews found that others could otherwise change "member since" on honest
  posts.
- The certificate in a SkeletonKey stands in a frame of our own, `BEGIN SKELETONKEY CERTIFICATE`, and its line
  ends with the member's name. The user chose this. Above the secret key, OpenSSH would refuse it.
- A new issuer needs a new webUI, because clients take the approvals from it.
- `ssh-key` (0.6.7) is only in the client. It would make a contract four times as large (measured), so the
  contracts rebuild the few fixed bytes themselves. Version 0.7 needs a second copy of the cryptography.
- A SkeletonKey with a passphrase is refused, with the command that removes it.
- The front page of the test board shrank from 959 to 837 KB. A note with a short text has 593 bytes.

Tested on 27 December, on private networks with Freenet 1.0.0: all 122 Rust tests, 44 browser tests, every
action of the admin with a second issuer whose key was "stolen", Freenet's merge check on 262 sets of
copies, and that OpenSSH 10.0 reads our certificates and SkeletonKeys and we read those that it made.

Tested later that day, by the user with a real split-ssh on a private network: `docs/keys.md`, "How the admin
signs". Not tested: the real network, another computer, a locked agent, the lines for `rc.local` in the recipe,
and the command `send`.

Three fresh reviews: the first two found 1 fault in the contracts and 12 points in `freechan-admin` and its
recipe, and the third, of the fixes, 8 more points. The worst two could make the admin delete honest posts for
good: banning a "member" whose key was the stolen issuer key, and sending an old ban of an issuer again after
a corrected one. All that matter are fixed, and the attacks of the third review were run again and fail. Nobody
has reviewed these last fixes. Left alone: two commands at the very same moment can lose a change to
`board.json`, and tests put a few small files in `/tmp`.

If a hash in `common/tests/signed_bytes.rs` ever fails, find out why. Do not simply write the new one there:
for some fields of a vote it is the only test that notices.

## The trial

1. Done on 27 December. What was learned is in `docs/launch.md`. Each signature opens a connection of its own,
   so Qubes asks each time: `members 10` asks ten times.
2. Done on 28 December. Name: testchan. Short name: `trial`. First tags: `meta`, `freenet`, `books`, `film`. Folder:
   `~/freechan-admin/freechan_test`. The motto is in the private notes. Friends make their own keys, so SkeletonKeys
   are only for those who cannot.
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
- `~/freechan-admin`: `programs` has `freechan-admin` and `freechan-annals`, built on 28 December from the code that is now on `master`.
  `freechan_test` has the public halves of the three throwaway keys for testchan (the user's decision), with the names that
  `freechan-admin start` wants. The secret halves are in the user's vault. The forwarders of these keys were started by hand,
  so they are gone after a restart: put them into `rc.local` then.
- `~/freechan-night`: also the measurements for voting (`vote`, `reputation`, `weigh`), pictures of sofiechan's buttons
  (`sofie`), and `layout.sh` and `two.sh`, which follow `docs/launch.md` with throwaway keys. `writer.cjs` writes threads and
  replies on a test board while somebody watches; its first line says how.
- `~/freechan-ssh-work`: scratch work of the session on keys. `board.sh` makes a fresh test board in `net`,
  `actions.sh` tries every action of the admin on it, `merge.sh` runs Freenet's merge check, and
  `review-a/mut.py` removes 80 safety checks one at a time. The user can delete the folder after the launch.
- `~/freechan-audit-work`: `cargo mutants` and its scripts. Can be deleted after the launch.

Freenet runs here as a user service that updates itself, connected to the real network on
port 7509. Never test on that node. Before a round of tests, copy `~/.local/bin/freenet` and `fdev`
into the test folder and use the copies, so that an update cannot change them halfway. Give every
test node its own `--ws-api-port`, or a restart of the service may stop it. `~/.cargo/bin/freenet`
is an older copy that riverjabber's tests use: leave it alone.

This computer has 8 processors and 16 GB of memory. Agents may use all of it.

The user is here most of the day until 1 January. Use that time to talk and decide.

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
  1.3 s for 4,000. For the new keys, see "Questions for the user".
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
- For later: "Copy link" on a post gives an address with `?__sandbox=1`, that of Freenet's frame. It works in a
  browser and in `freechan-admin` (tested), but is ugly to share.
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
- **A bug in a contract's rules.** The box gets a new address, and whoever opens a page carries the posts across. We
  still publish only one thing, a new webUI. `docs/launch.md`, "Moving to new contracts", is the recipe.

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
   - The names of fields are repeated in each note. Packing them tighter would make a first visit faster.
     The user was told in session 9 that this and the next idea wait until after the trial, and did not
     object. So does building the cryptography for speed, which makes checking a fifth faster and the file
     4% larger (measured).
   - The user's idea: could tag pages and profiles be one kind of contract? They share the notes and
     the steps. Fewer kinds means less to move, but kinds that share rules also move together.
8. **An always-on node.** Done; see above.
9. **Launch recipe and trial.** The recipe, the tools and the new keys are done. Then comes the trial: see
   the start of this file.

Before the launch:

10. **Moving a board to new contracts.** Done; see "The night of 27 December".
11. **Voting**, added to the trial board as our first real move. All is decided, in `docs/voting.md`. First the contracts: ballots,
    the reputation box, and no votes on one's own posts. Then the buttons, the numbers, folding, and the best reply on the front
    page. Remove `web/` after this.
12. **Keys made in the browser.** The webUI makes a key, shows
    its public half to send to the admin, and takes the certificate. Losing a key loses years of
    reputation, so keeping a safe copy must be easy.
13. **The read-only website**, for readers without Freenet. A small program writes each
    thread as plain HTML and CSS, without JavaScript, so it also works in Tor Browser at
    its strictest setting. It runs on our VPS, beside `freechan-annals`, which already
    sees every change and could write the pages. Discuss that with the user first. Then our web
    server must stop passing pages from the node; see the private notes.
14. **New posts appear by themselves.** Done; see "The night of 27 December".
15. **`freechan-delegate`**, to stay logged in after a reload. All is decided, in `docs/delegate.md`. It changes no contract, so it
    can follow the launch if time is short.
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

19. **Selling keys for Monero.** The user's plan since 27 December: no website, but a bot in a public
    room on River, on their own Raspberry Pi, with a Monero wallet that can only view. See
    `docs/keys.md`, "How people get in". The user watches the room and bans false bots by hand.
    The user's idea for the command: `/skellykey <public key>`, answered with the certificate. The bot should
    first tell newcomers to come under a fresh name: whoever reads the room can tie that name to all their
    posts. Or it takes requests in private, if River can do that.
    An older plan: the user's shop, a program of its own, checks a payment
    and hands out a key made in advance. It records which key went to which payment.
    Another idea of the user, in the style of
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

In the night of 27 December, before going to sleep:

- Moving a board works as in River: the browsers of those who read carry the posts, without a key. The user rejected
  `freechan-annals` for this. It keeps its one duty, unless there is a good reason.
- A page tells its reader of a new version as River's does, and may load it by itself, but never for a member who is
  logged in. It watches the box of our own webUI, so there is no extra signed note.

In the trial with split-ssh, 27 December:

- The launch gets new keys, not those of the trial. With the same page key the webUI would have the same address,
  and with the same admin key, posts of the trial would also be genuine on the real board.
- The board for friends uses the three throwaway keys of 27 December. The real board also gets an online qube of
  its own.
- Friends make their own keys and send the public half. `members` is only for those who cannot.
- The three keys stay separate. Deriving two from the admin key was looked at again and dropped: it needs a
  program of our own that reads the secret, and would let a thief of the admin key replace the webUI.
- The long addresses of posts stay as they are.
- `freechan-admin tags` only adds. Tags are never removed in practice.
- The short name of the board for friends is `trial`.
- Commands for the user have full paths, and do not change `PATH`.

In the session on keys, 27 December:

- The webUI goes into a small contract of our own.

In session 9:

- Rely on tools that others maintain, and use few of them. Our own way only where nothing exists.
- The keys, signatures and certificates of OpenSSH: `docs/keys.md` has all of it.
- The admin signs through split-ssh. The user accepts that Qubes does not show what is signed, and will
  run the real board from a qube of its own.
- No blind signatures. After the launch, a bot on River instead of a shop (session 19).
- The admin's help against floods moves to session 17.
- The programs say what they belong to: `freechan-admin`, `freechan-annals`.
- Explain formats with a small real example or a picture, and call things by one name: the *source* is the
  text we write; a *contract file* is the built rules; a *box* is a contract file with its settings and
  contents; a *list* is the front page, a tag page or a month of the archive.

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
- Use existing tools where they fit.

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
- How keys are made was left to the agent, until session 9 settled it.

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

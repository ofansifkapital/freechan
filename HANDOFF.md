# Handoff

Written on commit: 4ae308a6ceca5eb8c303ce6c636e8cc2876c5e31
Date: 29 December 2026
Branch: claude/freechan-delegate

Done: sessions 1 to 10, voting (11), new posts by themselves (14) and staying logged in (15). **testchan, the trial board, is on the real
Freenet since 29 December.** It was built from `257b64c`, so it has no voting, and logging in lasts only as long as the page is open.

**The plan changed on 29 December: members keep the threads, not our VPS.** See "Members keep the threads" below.

The order from here:

1. **`freechan-annals` is not installed**, neither on the VPS nor on the Raspberry Pi.
2. **The archive and the profiles are removed** (29 December, with the user), from the contracts, the clients and the tools. testchan keeps its own
   until its move (point 5). Then `contracts/built/profile.wasm` goes too. **Rehearse that move again first**, on a private
   board made with `contracts/built`: the last rehearsal still had both.
3. **A delegate keeps a box: tested on 29 December, on private networks.** See "Members keep the threads". `freechan-delegate` itself is not
   built yet.
4. **Rename the old delegate to `skeletonkey-delegate`, and build the new `freechan-delegate`**, after settling its open questions with the
   user, one at a time. testchan has no delegate yet, so the renaming logs nobody out.
5. testchan's first real move, to the contracts with voting: `docs/launch.md`, "Moving to new contracts", but without its step about
   `freechan-annals`. Only then is `contracts/built/` replaced, with `tools/build.sh contracts contracts/built`. The programs must be built again
   too. Both delegates arrive with the same webUI. Until this move, testchan's webUI can only be built from `257b64c`, because the new one needs a
   contract that testchan does not have. **Copy its `board.json` first, and use no new `freechan-admin` on it before the move:** once `approve` or
   `move` has saved that file, the old programs cannot read it any more (tested).
6. Then members get the address. Nobody has it yet.
7. Remove `freechan-annals`, its service file and what the documents say about it.

**How the user wants to work**, said on 29 December when a session went too fast: say what a step does, then wait for their yes, also when the step
stays on this computer. Show the full command. After a detour, say again where we are.

What freechan is: `docs/what-freechan-is.md`. How we work: `AGENTS.md`. We finish it with the user, one topic per session, in the
order below. The aim for the launch with the real keys is 1 January.

## Members keep the threads

Decided by the user on 29 December. A board should not depend on one server, as a forum does. **A thread lives as long as somebody is interested
in it.** Whoever wants to keep one clicks a button, and their own node keeps it. The admin does the same, for example on the Raspberry Pi. A
thread that nobody keeps may disappear, and that is right. The risk that everybody thinks somebody else keeps it is accepted: the readme and a
thread on the board will explain the button. No page of the board lists old threads. Whoever wants an archive saves one outside Freenet (see 20).

How it works, read in the source of Freenet 1.0.0 and in its issues:

- A node evicts first the boxes that nobody subscribes to, then those that only other nodes subscribe to through it, and last those that a program
  on the same computer subscribes to. It evicts nothing while there is room. A subscription of a delegate belongs to the last group, goes on when the
  browser is closed, and comes back after a restart.
- Freenet has no "pin". On 28 December its maintainer declined one and advised a delegate that subscribes, because the nodes along the way then
  hold the box too: <https://github.com/freenet/freenet-core/issues/5041>.
- One delegate can hold 256 subscriptions, and then drops the least active. The same program with other settings is another delegate, with 256 of
  its own. A node saves at most 4,096 for all delegates of all apps together.
- A delegate cannot end a single subscription (<https://github.com/freenet/freenet-core/issues/5600>, open). Removing the delegate ends all of its own. So
  the idea is **one small delegate for each kept thread**, with the thread in its settings. They share one program, which Freenet deletes only with
  the last of them.
- A delegate is not told when a subscription does not count (<https://github.com/freenet/freenet-core/issues/5565>, open).

Tested on 29 December with a trial delegate of about 30 lines, one for each box, and no page open:

- On a node that may hold 40 MB, 90 MB of other files pushed out all 3 files that were only opened, and none of 10 that were kept. The same
  again after a restart of the node: 3 of 3 threads and 10 of 10 files stayed, and nothing that was only opened.
- After one delegate was removed, its file was pushed out, and the 12 other boxes stayed. The shared program goes with the last delegate.
- A new reader found the threads and files on that one node, with their author gone and the gateway emptied.
- New replies arrived, also after a restart, and 11 minutes after another delegate was removed. **But threads that were only opened got them
  too**, on up to 8 connected nodes. So these small networks do not show whether keeping also brings the news on the real one.
- A node without any connection keeps its boxes but gets no news. When both ends of its only connection restarted at once, it needed more than
  2 minutes to come back.
- Not tested: the real network, a real browser that hands over the delegate, a node with thousands of boxes, and the limit of 256.

Agreed: it needs no SkeletonKey. The front page (with the tags and the bans), the webUI and the reputation box are kept for every user by
themselves. The button says that other nodes may see which threads somebody keeps, which can weaken a mask. Whoever needs more runs Freenet on a rented
server. A thread that nobody has any more needs a clear message, because Freenet searches for about a minute.

Settled with the user, one question at a time, on 29 December:

- Keeping a thread keeps everything: text, pictures, videos and previews. There is no setting for it.
- The page does the work, and the delegate stays tiny, because it must never change after its release. Each box has a delegate of its own,
  which subscribes to it and holds a short note for the page. It answers only whoever set it up.
- Opening a kept thread brings its keeping up to date: new pictures, those of hidden posts and banned members, and a move.
- Only the button keeps a thread, also one that the member starts. Everyone keeps the front page, all tag pages, the reputation box and the
  webUI by themselves.
- The page keeps a file only if its box belongs to our file contract and is no larger than our largest file needs, and if the webUI
  would show it. No contract can check this: a post can name the address of any box.
- Nobody reports full threads. The admin sees them in the webUI, and closes them.

## Questions for the user

One at a time.

1. **How many notes may a page hold?** A full front page takes 1.3 s to check with few authors, and 3.0 s when all 4,000 notes have
   different ones (measured on a Core Ultra 7 155H). Freenet stops a check after 5 s. The user finds this fast enough, and says to
   think of a Raspberry Pi 5 at least. Measure on a Pi during the trial, then ask once more.
2. **May a page load a new version by itself for a member who is logged in?** Until now the answer was never. But members now stay
   logged in, so their pages would hardly ever do it. Now a new version could wait only while something is being written.

## What the last sessions did

**Publishing testchan** (29 December). Steps 1 to 8 of `docs/launch.md` went as written there, with the real vault and on the real network. The
contracts and programs came out byte for byte as before. Another node of the user, on the same computer, showed the
webUI and the front page with its tags. There are no members and no posts yet.

**Shell variables in braces.** Both scripts in `tools/` follow the user's rule now. They make the same files as before.

**Voting** (`claude/voting`). `docs/design.md`, "Voting", says how it works and what it costs. The user chose the weights (formula A),
tried the buttons in Firefox too, and likes them. A fresh review found no fault in the contracts, five in the client and one missing
step in the move instructions. All are repaired, each with a test that fails without the repair.

**Full threads.** A thread with 500 posts says so and has no form. `freechan-annals` prints `full, to be closed: <link>` once a day
until the admin closes it. A box cannot close itself for good, because two copies can each get another last reply.

**The admin's duties**, in `docs/launch.md`. The user, on 28 December: "We shouldn't try to "algorithmize" good human governance."
Noticing floods, banning, raising the price or stopping to issue keys is a person's work. So the limits for each member stay as they
are: 100 replies in a thread, 200 notes on the front page.

**Staying logged in** (`claude/delegate`). `docs/keys.md`, "Staying logged in". Built as decided. **A change of
`delegate/freechan-delegate.wasm` logs everyone out**, and carrying a key from an old delegate to a new one is not built. After the
first release, change it only together with that.

Four fresh reviews found no way to get the key out without the member's yes. The first two found that "Import ID" and "Log out" could
throw away the key of another member who had logged in in another tab. The delegate now refuses both, and the fourth review found
nothing that should change in it before the first release. What was repaired has tests that notice when the repair is gone. Two small
repairs came after the last review, and nobody else has read them: `5098639`, a hidden post shows no nickname, and the commit "a slow
first ballot does not replace the next one".

**A rehearsal of the trial**, on three private nodes, with the words of `docs/launch.md`: publishing from `master`, certifying, writing at two
nodes, banning, closing, `freechan-annals` on the third node, and then the first move to `claude/delegate`. All of it worked, and the
address stayed the same. It used `d31ffcb`, without the last repairs. `~/freechan-admin/programs` is byte for byte what `master` builds. Not tried yet: `cargo install` in step 1,
and our VPS.

The user tried staying logged in on 28 December, before the second review: all steps worked, and they like it. Unsent text that is lost when a node restarts is not our concern.

**A key is certified only once.** `freechan-admin certify` refuses a key that this issuer has admitted already. A second certificate is
the admin's error, says the user, and whoever lost their SkeletonKey gets no help. In the boxes the older of two certificates still
counts, so that all copies agree; the user agreed to keep that. testchan's programs, built from `master`, do not refuse yet.

In a real Firefox (153, without a screen) importing, exporting, signing and logging out work. There we also found that after a move, a
reply to one's own thread could fail for good. It came from the archive. The repair, `05c77fa`, went with it: no other box needs it (read, and tested for a tag page).

Tested, on private networks with Freenet 1.0.0 only: 183 Rust tests and all 67 browser tests, in one run on a new board;
`fdev verify-merge` on
327 sets of copies; a board made with exactly `contracts/built` moved to the contracts with voting, and its threads, votes and bans
came along. Not tested: posting on the real network, a Raspberry Pi and Safari.
After the archive and the profiles were removed: 169 Rust tests, all 66 browser tests, and `fdev verify-merge` on 70 sets of front and tag pages.

A fresh agent reviewed these two removals. It found that a ban could miss a thread for good, and that the webUI then showed the replies of
the banned member, on a board that never moved. Repaired, with a test in Rust and one in the browser that fail without the repair. It also
found promises about `freechan-annals` in the documents that were no longer true. After the repairs: 170 Rust tests, all 67 browser tests, and
`fdev verify-merge` on 239 sets of copies of all three boxes. **The repair itself was not reviewed.**

Left alone:

- After a move, a vote can take a minute or two to reach the reputation box, because Freenet needs about a minute to give up on a
  box that is missing. It goes on by itself.
- A count in the reputation box can stay wrong by one when an answer is lost. `docs/design.md`, "Sending a vote", lists the cases.
- When a node restarts, Freenet loads the page again, and unsent text is lost.
- If the board drops an issuer, a member with a certificate from it looks logged out, and only the same key with a new certificate can log
  in on that node. A change of the page alone can repair this.
- `certify` looks only in the list of the issuer that signs. So after an issuer key was stolen, a member can get a second certificate from
  the new one. That is on purpose: whoever the ban of the old issuer threw out by mistake needs it.
- An import that fails after Escape has closed its window does not say why. The page goes on saying that nobody is logged in.
- A page can go on showing a vote that is not the member's last one: on the front page, when they changed it at once on a slow connection and
  left the thread; and when they took it back in another tab. The ballot is right. Comparing the dates of ballots would repair both.
- A member's first two ballots in one thread can have the same date, 0, if the first is slow. Then the older vote can win there (read, not
  tested). The page shows it, and a click corrects it. In the reputation box this is repaired.
- When a member clicks twice on a vote within a second, "received" can disappear early. The vote is right.
- No test notices if the page follows a login elsewhere while a post is on
  its way.

## The trial

`wasm-bindgen` is not on the user's path. Instead of `cargo install`, use the copy that is here already, the same version:
`export PATH=~/freechan-webui-work/tools/bin:${PATH}`

1. Done on 27 December. Each signature opens a connection of its own, so Qubes asks each time: `members 10` asks ten times.
2. Done on 28 December. The board is testchan, its short name `trial`, its folder `~/freechan-admin/freechan_test`. Friends make their own keys, so
   SkeletonKeys are only for those who cannot.
3. Done on 29 December. The address is in the file `address` in that folder.
4. The rest is in "The order from here". The comparison of the VPS with the Raspberry Pi is dropped.

A stress test of the real network gets a board of its own, `stresschan`.

## On this computer, outside the repository

- `~/freechan-private-notes.md`: what must not be public, with the state of our VPS and of the user's Raspberry Pi. Never copy it here.
- `~/freechan-admin`: `programs`, built on 28 December from `257b64c`, and `freechan_test`, the folder of testchan. **It is the only record of
  what was signed and which webUI was the last**, so the user should keep a copy. It has the public halves of three throwaway keys. The secret halves are in the user's vault. The forwarders of these keys were started by hand, so they
  are gone after a restart: put them into `rc.local` then.
- `~/freechan-webui-work`: tools for tests. `. env.sh` sets the paths, `bin1` has Freenet 1.0.0 and `fdev`, `par.sh <packages>` runs
  Rust tests side by side, and `commit.sh` commits what is staged in the way that `AGENTS.md` wants.
- `~/freechan-voting`: the tests of voting and of the delegate. The private test board that runs since 29 December, on ports 7571 and 7572, is
  in `~/freechan-ban/net`: stop it with `tools/test-board.sh stop ~/freechan-ban/net` before starting another. Start the scripts with `sh`. The voting tests need a fresh board, or old votes make them fail. `ff.py` tries the login in a real Firefox. `all.sh` runs every browser test on a fresh board (about 5 minutes; only once at a time),
  `moves.sh` only the moves, and `break.py` takes checks out of the voting code to see whether tests notice.
- `~/freechan-keep`: the trial delegate, the program that tested it (`driver`, networks 1 to 4) and its `results`.
- `~/freechan-rehearsal`: the rehearsal. `net.sh` starts three private nodes, `use.cjs` plays the members. Can go after the trial.
- `~/freechan-node-work`: the source of Freenet 1.0.0, and networks of 5 and 14 nodes. Keep it until after the trial.
- `~/freechan-survey.md` and `~/freechan-survey-work`: keep them until the launch. The cards (`t_...`) are the notes of an earlier
  agent, in `watch/freenet-watch/kanban.db` there.
- Can go when the user agrees: `~/freechan-review-voting`, `~/freechan-review-delegate`, `~/freechan-review-repairs`, `~/freechan-review-last`, `~/freechan-review-third`, `~/freechan-review-fourth`. After the trial
  `~/freechan-night`, after the launch `~/freechan-ssh-work` and `~/freechan-audit-work`. The disk has 200 GB since 28 December.

Freenet runs here as a user service that updates itself, connected to the real network on port 7509. **Never test on that node.** Use
copies of the programs, so that an update cannot change them halfway, and give every test node its own `--ws-api-port`.
`~/.cargo/bin/freenet` is an older copy that riverjabber's tests use: leave it alone. This computer has 8 processors and 16 GB of memory.

## What we learned

About Freenet 1.0.0 (tested, if nothing else is said):

- It takes 60 s to give up on a box that does not exist, on a larger network. On two private nodes it answers at once.
- A change to a box that does not exist gives an error within milliseconds. Making a box that exists merges the two.
- It has no setting to keep a box for ever, and following lasts only while the program is connected (read). `MAX_HOSTING_DISK`, in
  bytes, sets how much disk it may use.
- A delegate is told which page asks. It keeps its secrets when the node restarts, and old versions of what is only replaced.
- As a system service under an account of its own: run the official `install.sh` as that account with `FREENET_NO_SERVICE=1`, then
  `sudo env SUDO_USER=<account> <its home>/.local/bin/freenet service install --system`. Our settings go in a file in
  `freenet.service.d/`, because Freenet stops updating a service file that was edited (read).

About tests:

- A contract: use only what Freenet calls. Send each forged record alone, in a copy, and in a new box. Merge copies that really differ,
  and three of them, also at each limit. `FREECHAN_COPIES=<folder> cargo test -p freechan-thread-shard` writes copies for
  `fdev verify-merge`.
- Take single checks out and see whether a test notices. This found more than anything else.
- If a hash in `common/tests/signed_bytes.rs` fails, find out why. Do not simply write the new one there.
- A browser test finds its thread by its link or title, because the front page moves. A login belongs to the node, so tests that run
  at the same time share it, and a thread that the member voted against is folded for them.
- Votes and pictures come a moment after a list: wait for them before comparing text.

About the webUI: links need `data-freenet-no-intercept`, or a click closes the connection. Freenet's page wrapper owns the address
bar. A file to save must be a `blob:` link, because browsers keep the address of a download. "Copy link" gives an address with
`?__sandbox=1`, which works but is ugly to share.

## The archive

The repository until 25 December 2026, with its whole history, is on the user's server under the name `freechan-old`. It must never
become public: never push to GitHub from a clone of it, and never add it as a remote here. Its files up to session 2 are on `master`
at `bca0192`; the older reports and browser tests are on `private-records`. To look something up, clone it into a folder outside this
repository, for example `git show bca0192:docs/decisions/0031-clearnet-mirror.md`. Check a file against the private notes before
copying anything from it.

## How a fix reaches people

The user pictures a contract as a box with two compartments: the rules, and the contents. Keep using that picture.

- **A bug in the webUI.** The webUI is the contents of its own box. We sign a new one with a higher version number. The address stays.
- **A bug in a contract's rules.** The box gets a new address, and whoever opens a page carries the posts across. We still publish
  only one thing, a new webUI.
- **A bug in the delegate.** See "Staying logged in" above.

## Sessions that are left

The numbers are those of 25 December. Older notes may use others.

12. **Keys made in the browser.** Today a new member needs `ssh-keygen`. Decided on 29 December, not built:
    1. "New ID", beside "Import ID", makes a key and shows the name that comes from it.
    2. The member saves the key, as a file or by copying. Only then does the page go on. freechan keeps nothing for them until they are
       a member: guarding the key is their own task, and we want as little code as possible. So the delegate does not change.
    3. The page shows the public half with a "Copy" button, and a link to our lobby room on River, where the user or a bot signs it. It
       says to join there under a fresh name, because whoever reads the room can tie that name to the key.
    4. The member brings the saved key and the certificate, and is logged in. "Import ID" takes only a whole SkeletonKey today, so it
       must learn to take the two apart. Then the page offers the whole SkeletonKey to save.

    Ask the user: may they make another key until they like the name? Recommended: yes, `ssh-keygen` allows it too. Find out: how River's
    invitation links with a proof of work behave, whether they expire, and where the board keeps the link. The randomness must come from
    the browser (`crypto.getRandomValues`, through `getrandom`). No contract changes. Test in Chromium and Firefox: all the steps,
    with a reload before the last; a key that `ssh-keygen` accepts; a damaged certificate, and one for another key.
13. **The read-only website**, for readers without Freenet: plain HTML and CSS, without JavaScript, so it also works in Tor Browser at its
    strictest setting. It was to run beside `freechan-annals`, which is going away, so discuss with the user where its pages come from. Then our web
    server must stop passing pages from the node; see the private notes.
16. **Faster posting.** On the old webUI, a thread with an image took 7 s on a fast connection and 11 s on a slow one. Show the member's own
    post at once, show the progress of an upload, and retry when a node is busy.
17. **The admin's help against floods.** `freechan-admin` should find posts with dates in the future, to ban their members, and send the
    notes that were pushed out to the front page again. No new limits for members without asking.
21. **A vanity address for the webUI.** The user would like the address of the real board to start with a word of their choice, in any mix of
    capitals. Ask them for the word, and never write it here. It is a luxury, but it must be settled before the launch, because the address
    stays for the life of the board. Investigate first, then decide with the user:
    - The address is a hash of the built `freechan-page` and its settings, which are the public page key (read in the source). So the only way
      is to try until one fits. Each further letter makes that many times longer, and base58 has no `0`, `O`, `I` or `l`.
    - One way: a new page key for each try. No contract changes, but the search handles secret keys, so only the user may run it, offline.
    - The other: a free number in the settings, beside the key. No secrets, and probably much faster (assumed), but it changes the contract
      of the webUI. That is possible only before the launch, and testchan must keep its own.
    - Not done yet: measure the speed of both, and look for generators that others in the Freenet community may have made.
18. **Launch.** Final build, real keys, publish. This is a new board with new addresses, and trial posts do not come along.

After the launch:

19. **Selling keys for Monero.** No website, but a bot in a public room on River, on the user's Raspberry Pi, with a wallet that can only
    view. The user's idea: `/skellykey <public key>`, answered with the certificate. The bot should first tell newcomers to come under a
    fresh name, because whoever reads the room can tie that name to all their posts. The user watches the room and bans false bots by hand.
    `docs/keys.md`, "How people get in". Older idea: a separate address whose view key is public, so that anyone can check what came in.
20. **A client for Emacs.** The user wants to write `freechan.el`. Give it a small command-line program on the shared client code that
    prints JSON, as `riverctl` does for River.
    It also saves the threads outside Freenet, under `~/freechan/<name of the board>/threads/`, as mbsync does with mail. If it saves the signed
    records and not only the text, anyone can put a lost thread back from there, without a key.

If time runs out, 16 and 17 can follow the launch. One idea is possible only before it, and waits for the trial: packing the names of
fields in each note tighter.

## Decided by the user

What the documents do not say already.

- The keys: the launch gets new ones, not those of the trial. The three stay separate. The real board gets an online qube of its own.
  The real keys stay offline, and no agent sees them. The user alone moderates.
- Anyone who pays gets a key, without an invitation. About 5 dollars keeps most disruptors out. No blind signatures, no Ghost Keys.
- Where Freenet's own apps have a way of doing something, follow it, judging case by case.
- Rely on tools that others maintain, and use few of them. Our own way only where nothing exists.
- Moving a board works as in River.
- For a program that gets a box and its changes from a node, say "subscribe", as Freenet does, not "follow". Older texts and the code still say "follow".
- A page may load a new version by itself, but never for a member who is logged in.
- The look: as close to sofiechan as we can. What differs: our logo, tags written as `/ general / craft /`, "12 posts" with the first
  post counted, a list of all tags below the threads, a slightly darker grey, and no sign for "connected". The buttons to vote are
  disabled on one's own posts.
- "Live: on" stays as it is. "Get SkeletonKey" waits for the bot.
- Members convert their files themselves, and see to hidden data such as places.
- The list of rude words that names must not contain is good as it is. After the trial starts, a change would rename members.
- A ban removes everything that the member wrote, except the first posts of threads they started. Simple is worth the loss.
- Tags are never removed in practice.
- No profile pages. The thread is what counts. Members can list their own threads in one thread, under a tag such as `/ posters /`. The admin
  hides threads that somebody starts in another member's name.
- Prefer changes that make the design simpler.
- Commands for the user have full paths, show what they did, and do not change `PATH`.
- Explain formats with a small real example, and call things by one name: the *source* is the text we write; a *contract file* is the built
  rules; a *box* is a contract file with its settings and contents; a *list* is the front page or a tag page.
- The smaller problems are acceptable for the trial, but not for the launch.
- 29 December and 1 January are aims, not deadlines. Do the work well, and see when it is ready.

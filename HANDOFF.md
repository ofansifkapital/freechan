# Handoff

Written on commit: c1ba775
Date: 1 January 2027
Branch: claude/skellybot-on-the-pi

Done: sessions 1 to 12, new posts by themselves (14), staying logged in (15), faster new threads (16), keeping threads, "New ID", the number beside the key of the webUI (21), the small faults, skellybot, only signing (19), the first friend on testchan, and **skellybot on the user's Raspberry Pi, with an open room on River**.

**testchan, the trial board, works on the real Freenet with everything that a friend needs.** Its webUI was published on 31 December from `85321f2`, with the bot as a second issuer. A friend opens the public link of the room, asks the bot for a certificate, and logs in. The user's friends have the address that is new since 30 December.

The order from here. The user's plan of 30 December: heavy work ends on 3 January, then they and their friends use testchan until 10 January, with only repairs and small changes.

1. **Next session: the way in** (12 below), agreed on 1 January. Friends are testing now, and this is the first thing they meet.
2. **Help against floods** (17), before the launch if there is time, or after it.
3. **The launch** (18), after 10 January. `freevain` is ready for its search. What the search needs is final: `contracts/built/page.wasm`. The real page key comes from the user.

After the launch: 13, the payments of 19, and 20.

Still not tried on the real network: a move of a board that has posts to new contracts, a phone, and Safari. Freenet 1.0.3 came out in the night to 1 January. The user's node here installed it by itself. Our tests used 1.0.2 and older.

## What must not change, and how to work

**From now on `contracts/built/page.wasm` must not change**: the search for the real address uses this file (sha256 `807a8d55...`). Any change to `contracts/freechan-page` or to what it
uses in `common/`, also an update of a package or of the compiler, can give another file. Then the address and a number that was found are worth nothing.

**Neither delegate may change**: members have both since testchan's move. Another `skeletonkey-delegate` logs everyone out, and another `freechan-delegate` forgets which threads
people keep.

**How the user wants to work**, said on 29 December when a session went too fast, and again on 30 December: say what a step does, then wait for their yes, also when the step stays on this computer. Show the full command. After a detour, say again where we are, and what comes next. What worked: one
step, one command, the reason for it, and a check that they can see, in short messages. What did not: long reports, sizes in bytes, and work of an hour that they only saw as a result.

**A goal of the whole work, set by the user on 29 December: they want to be able to run their board on their own, with skill.** So let them do the steps of an
admin themselves, one at a time, and give them a check that they can see with their own eyes. Explain with a thing that one
can picture and a small real example, not with definitions: a box with a glass front, the webUI in it, and `page.wasm` as its lock.

What freechan is: `docs/what-freechan-is.md`. How we work: `AGENTS.md`. We finish it with the user, one topic per session, in the
order below. The user's plan of 30 December: the heavy work is finished by 3 January, then they and their friends use testchan until 10 January, with only repairs and
small changes. The launch with the real keys comes after that.

## Keeping threads

Decided by the user on 29 December: a board should not depend on one server. **A thread lives as long as somebody is interested in it.** The admin
clicks the button too, for example on the Raspberry Pi. A thread that nobody keeps may disappear, and that is right. The risk that everybody thinks somebody
else keeps it is accepted. No page of the board lists old threads. Whoever wants an archive saves one outside Freenet (see 20).

`docs/design.md`, "Keeping the board", says how it works, what it cannot do, and what it costs. Settled with the user, one question at a time:

- Keeping a thread keeps everything: text, pictures, videos and previews. There is no setting for it.
- The page does the work, and the delegate stays tiny, because it must never change after its release.
- Only the button keeps a thread, also one that the member starts. Everyone keeps the front page, all tag pages, the reputation box and the webUI by
  themselves.
- The page keeps a file only if the webUI would show it. No contract can check this: a post can name the address of any box.
- Nobody reports full threads. The admin sees them in the webUI, and closes them.

Built on the same day. What it cannot do, and what the user decided about it:

- **Letting go works only in part.** Freenet 1.0.0 gives a web page no way to end what a delegate keeps (read in its source, and seen in a node). The node
  stops adding, but holds what it has. Our delegate asks to unsubscribe all the same, so this should work without a change of the delegate once Freenet
  allows it: <https://github.com/freenet/freenet-core/issues/5600>. The button says so. **Decided: release it as it is.**
- **Other Freenet apps that a member opens can find out which threads they keep**, by asking the node for our delegates, or by measuring how fast a thread
  arrives (both read, not tried). **Decided: leave it.** A random secret in the settings would stop only the first way. River, Delta and Ghost Keys have
  one delegate for the whole app, so asking for that does not give away a room, but the second way works against them too.
- **About four full threads with pictures fill the list of 4,096 subscriptions** that a node remembers, for all apps together. This comes from one
  delegate for each box. Keeping goes on beyond that, but after a restart the thread must be opened once. The user was told.

Known, and left alone for good (the user agreed on 30 December):

- A post can name a box of up to 50 MB that is not ours. It is loaded once by whoever keeps the thread, up to 8 at a time, and then refused for good.
- A file whose box is there but does not have the name in the post counts as "not found yet", and is asked for at each visit (assumed).
- For a program outside the browser, the owner in the settings is zeros. If a node takes connections from other computers, these can read and
  delete its notes (read). No such program exists yet.
- With a full disk, nobody can let go of a thread, because that begins with a mark in its note. The button says why, and shows the thread as kept.
- If a slow tab closes at the wrong moment while another one lets go, up to 8 files can stay kept that no note knows (read).
- Not tested: the real network, a Raspberry Pi, Firefox and Safari.

How it was tested, on private networks with Freenet 1.0.0: 202 Rust tests, and all 70 browser tests in one run on a new board. With the real delegate, by a
program outside the browser: a full thread with 1,001 boxes, a restart of the node, and two clients that keep and let go at the same time.

One agent reviewed it twice, and found faults in the delegate and around it. All that could lose or bring back a kept thread is repaired. **Then a fresh agent read
the delegate, tried it on a real node, and found it fit to be released as it is.** It found more in the code around it, and that is repaired too, with
tests that failed before, except for a click that could get lost (only read). Nobody else has read these last repairs. They do not touch the delegate.

## What the last sessions did

The long version of everything before 31 December is in `git show 85321f2:HANDOFF.md`. **What is "left alone" here stays that way, also for the launch. Do not bring it up again.**

**Skellybot on the Pi** (31 December and 1 January). The user typed every command, with skellybot's `README.md`, which was rewritten on the way. Skellybot's branch is `claude/own-account`. Its Rust source did not change. Decided by the user:

- The bot has a system account of its own, without a login, and sees only its own folder and the Freenet node. A second account, `riverctl-builder`, builds the newest `riverctl` once a day,
  because the user does not want to do that by hand. A fault in Linux itself is not in their threat model.
- The room on River has "Anyone can join", one public link for everybody, and is not listed in "Discover". The lobby of the real board shall work the same way. The bot itself came in with an invitation, because River keeps only the
  newest two messages of a newcomer.
- The node on the Pi is there for the bot only. Nobody logs in to freechan or River through it, because any program that reaches a node can pretend to be one of its pages (read in Freenet's source).

Seen on the real network, for the first time:

- A stranger came in through the public link, got a certificate at once, logged in and posted. So the bot, River's own page and an open room work together.
- A logged-in page of a member counted down, loaded the new webUI by itself, and stayed logged in.
- Cost for a Raspberry Pi 4, over 4.5 hours: half a percent of one processor for the bot, 6 MB at most. The node needs 13% of one processor and 1.9 GB. Building `riverctl` takes 28 minutes and 1.4 GB, and only when there is a new version.
- After a whole night without a message, the bot answered in 5 to 6 s. So the looks are enough, and River's stream is not needed beside them.
- In that night the node of the Pi refused connections for about 30 s, probably to update itself (not checked). The bot went on by itself. The timer of the updater ran too.

Also tested, on a private Freenet: the bot with its locks passes `tests/river.sh`, and three strangers who came in without an invitation each got the right certificate.

A fresh agent read the branch. The bot is sound, but the locks had gaps: a restart of Debian's firewall service removed the bot's rule, the bot could still ask other services for names on the internet, and the builder could reach devices at
home that have a public IPv6 address. All are repaired, tested with stand-ins here, and run on the Pi. Nobody else has read these repairs. Known, and in the `README.md`: nobody checks a new `riverctl` before the bot runs it.

**River saves the description of a room only when one clicks outside the field.** It takes markdown, and at most 500 characters.

**The first friend** (31 December). The user played a friend in Firefox at two nodes: "New ID", a certificate made by hand, "Import ID", replies, votes, and a ban of a second key. All of it worked. Most things came at once, taking a vote back took 10 s once, and the ban
about 60 s, with two threads and four tags. **A link without the second part after `#/p/` means the first post, and a ban with it hits whoever started the thread.** The question names the member, so read it. To check a link, run `ban` up to its question on a copy of the board's folder without the `.agent` links.

**Skellybot, only signing** (31 December). In a repository of its own, `~/.local/gits/skellybot`, with branches and remotes like those of freechan. Its `README.md` says what it answers.

- It looks at the room every 10 seconds, instead of using River's stream of new messages, which can go silent without stopping (riverjabber found this). So it also answers what was written while it was off. A look does not subscribe to
  the room. If answers ever come late, run `riverctl message stream --subscribe` beside the looks. The stream alone is not enough.
- A secret key gets the warning in any message. An answered message is never answered again, also after an edit. If the bot cannot sign, it says to tell the admin, and that key does not count.
- At most ten new keys a day, for everybody together. A fresh agent found no way to an 11th key, to have something else signed, or to run a command.

Left alone: with a full disk or a power failure at the wrong moment, a key can be signed without its certificate being kept, and the bot then says to make a new one. Whoever sends the public key of the admin gets a false alarm. Somebody who
writes `/skellybot` again and again gets an answer each time. The user bans such people by hand.

**The small faults** (30 December). The user's measure: freechan stays small, and a mistake of a member who pastes too much is not our problem. "I have saved it" unlocks only after a copy or a saved file. "Import ID" has one box, for the secret key with the certificate below it.
Left alone: on a phone, a certificate that is pasted after the file was chosen can land inside the key, and the page calls the key damaged. "Cancel" and a new try help. No test covers "Copy it by hand".

**Faster new threads** (30 December). The box of a new thread is made at once, and the picture and its preview go out at the same time, before the post. On 14 private nodes with 50 ms of delay, a new thread took 3.5, 0.7 and 3.6 s instead of 7.9, 5.3 and 8.0 s. On the real network, once: 7.8 s.
The five buttons at the upper right are lowercase, and **only these**. A page loads a new version by itself unless something could be lost: `docs/design.md`, "Moving to new contracts".
Decided against: `freechan-admin tags` does not make the pages of new tags, a post is not shown before Freenet has it, and nothing is sent again by itself. Left alone: a page waits up to 2 minutes for each round while "Keep" looks for a file that nobody has. A name typed
without any text, and the place in a long thread, are not kept when a page loads again.

**The number beside the key** (30 December). `docs/launch.md`, "Another address for the webUI". The webUI's contract takes only a key together with a number, which is in the text file `page.number`. testchan moved with it, with the number 0. Its old page is still on Freenet,
but it does not know the bot. Its folder is deleted, because the user's friends have the new address. Left alone: a webUI that is signed for one number is valid at every number of the same key, so each board needs a page key of its own.

**"New ID"** (29 and 30 December). `docs/keys.md`, "The SkeletonKey". People may make another key until they like the name. Left alone: a sentence after the certificate that names its first word makes it "damaged".

**Before that:**

- **Impostors:** the admin bans them. `docs/launch.md`, "The admin's duties".
- **testchan's move to other contracts** (29 December) was rehearsed on private nodes, and then done on the real network. Threads, a picture, a closed thread and a ban came along. No fault was found in the programs.
- **Claude posts on testchan as `claudia`**, and says so openly. The user certified that key.
- **Voting.** `docs/design.md`, "Voting". The user chose the weights (formula A) and likes the buttons.
- **Full threads.** A thread with 500 posts says so and has no form, until the admin closes it.
- **The admin's duties.** The user, on 28 December: "We shouldn't try to "algorithmize" good human governance." Noticing floods, banning, raising the price or stopping to issue keys is a person's work. So the limits for each
  member stay as they are: 100 replies in a thread, 200 notes on the front page.
- **Staying logged in.** `docs/keys.md`. Carrying a key from an old delegate to a new one is not built. After the first release, change the delegate only together with that. Four fresh reviews found no way to get the key out without the member's yes.
- **A key is certified only once.** `freechan-admin certify` refuses a key that this issuer has admitted already. Whoever lost their SkeletonKey gets no help.
- A front page that stays open gets new posts, but no new votes, and its times stand still until something on the page changes. The user saw it, and left it.

Left alone for good, as the user agreed on 30 December:

- After a move, a vote can take a minute or two to reach the reputation box, because Freenet needs about a minute to give up on a
  box that is missing. It goes on by itself.
- A count in the reputation box can stay wrong by one when an answer is lost. `docs/design.md`, "Sending a vote", lists the cases.
- When a node restarts, Freenet loads the page again, and unsent text is lost.
- If the board drops an issuer, a member with a certificate from it looks logged out, and only the same key with a new certificate can log
  in on that node. A change of the page alone can repair this. Our tools and guides never drop one (read): they add issuers, or ban them.
- `certify` looks only in the list of the issuer that signs. So after an issuer key was stolen, a member can get a second certificate from
  the new one. That is on purpose: whoever the ban of the old issuer threw out by mistake needs it.
- An import that fails after Escape has closed its window does not say why. The page goes on saying that nobody is logged in.
- A page can go on showing a vote that is not the member's last one: on the front page, when they changed it at once on a slow connection and
  left the thread; and when they took it back in another tab. The ballot is right. Comparing the dates of ballots would repair both.
- A member's first two ballots in one thread can have the same date, 0, if the first is slow. Then the older vote can win there (read, not
  tested). The page shows it, and a click corrects it. In the reputation box this is repaired.
- When a member clicks twice on a vote within a second, "received" can disappear early. The vote is right.

## The trial

`wasm-bindgen` is not on the user's path, and `tools/build.sh page` stops without it. Use the copy that is here already, the same version:
`PATH=~/freechan-work/webui-work/tools/bin:${PATH} tools/build.sh page ${board}`

The board is testchan, its short name `trial`, its folder `~/freechan-admin/testchan`, and its address is in the file `address` there. Each signature opens a connection of its own, so Qubes asks each time.
Friends make their own keys and get a certificate from the bot. SkeletonKeys made by hand are only for those who cannot. A stress test of the real network gets a board of its own, `stresschan`.

## On this computer, outside the repository

**All our work folders are in `~/freechan-work`** since the evening of 30 December. New boards and builds go there too, and are deleted at the end of the session. Make no new folder directly in
the home folder. What old builds left there was deleted with the user's yes, except `keep/target` and `night2/lab/target`, so other tools need a build first. The paths in the scripts were changed too, but not every script was run again.

- `~/freechan-private-notes.md`: what must not be public, with the state of our VPS and of the user's Raspberry Pi. Never copy it here.
- `~/freechan-admin`: `testchan`, the folder of the board; `programs`, whose `freechan-admin` was built on 30 December from `8ac3bc2` and need not be built again for what came after; and `skellybot-records`, copies of the list of keys that the bot
  signed, one folder for each copy, named after the time in UTC. Skellybot's `README.md`, "Running it", has the command. **`testchan` is the only record of what was signed and which webUI was the last**, so the user should keep a copy.
  The secret keys are in the user's vault. The forwarders of these keys were started by hand, so they are gone after a restart: put them into `rc.local` then.
- `~/freechan-work/webui-work`: tools for tests. `. env.sh` sets the paths, `bin1` has Freenet 1.0.0 and `fdev`, `par.sh <packages>` runs
  Rust tests side by side, and `commit.sh` commits what is staged in the way that `AGENTS.md` wants.
- `~/freechan-work/voting`: the tests of voting and of staying logged in. `env.sh` sets the paths. Start the scripts with `sh`. The voting tests need a fresh
  board, or old votes make them fail. `ff.py` tries the login in a real Firefox. `moves.sh` runs only the moves, and `break.py` takes checks out of the
  voting code to see whether tests notice.
- `~/freechan-claudia`: Claude's own SkeletonKey for testchan, and `post.cjs`, which posts a thread there, says how long each step took, and logs out again. Each post needs the user's yes, also for the picture.
- `~/freechan-work/keep`: `allkeep.sh <name>` makes a fresh private test board in `~/freechan-work/keep/<name>` and runs every browser test on it (about 5 minutes, only
  once at a time). `scale/` keeps a thread of any size with the real delegate, also from two tabs at once, on a network that `net.sh 1 start G`,
  `A` and `K` starts. `results/` has the logs. No board there is running. The boards `board` to `board9`, and `driver` with the trial delegate, can go when the
  user agrees.
- `~/freechan-work/night2`: the night to 30 December. `suite.sh <name> <projects>` starts a fresh private board in a network namespace of its own and runs a part of the browser
  tests there, so several run side by side. `ffnew.py` tries "New ID" in a real Firefox. `slownet.sh <name> <nodes> <delay>` times each step of a new thread on slow private nodes. `lab/` has the programs
  for that and for the vanity addresses. No board there is running.
- `~/freechan-work/speed`: `bin` has Freenet 1.0.2. `suite.sh <name> <projects>` is the newer one of `night2`, with that Freenet: the whole set took 5 minutes as four boards side by side, `reading login`, `keep live`, `writing`,
  and `node move`. It refuses a board that is there already: before, the tests then ran on the old page, and passed.
  `in.sh <command>` runs something in a private network that stays, for one board and many tries. `timing.rs` and `slownet.sh` time new threads with the client's own code, on slow private nodes. Both need a build first.
- `~/freechan-work/rehearsal`: the rehearsal. `net.sh` starts three private nodes, `use.cjs` plays the members. Can go after the trial.
- `~/freechan-work/node-work`: the source of Freenet 1.0.0, and networks of 5 and 14 nodes. Keep it until after the trial.
- `~/freechan-survey.md` and `~/freechan-work/survey-work`: keep them until the launch. The cards (`t_...`) are the notes of an earlier
  agent, in `watch/freenet-watch/kanban.db` there.
- Can go when the user agrees: after the trial `~/freechan-work/night`, after the launch `~/freechan-work/ssh-work` and `~/freechan-work/audit-work`. `target` in this repository has build output, and can go too. The disk has 200 GB since 28 December.

Freenet runs here as a user service that updates itself, connected to the real network on port 7509. **Never test on that node.** Use
copies of the programs, so that an update cannot change them halfway, and give every test node its own `--ws-api-port`.
`~/.cargo/bin/freenet` is an older copy that riverjabber's tests use: leave it alone. This computer has 8 processors and 16 GB of memory.

## What we learned

About Freenet 1.0.0 (tested, if nothing else is said):

- It takes 60 s to give up on a box that does not exist, on a larger network. On two private nodes it answers at once. The real node with 61 connections needed 3 to 5 s.
- A change to a box that does not exist gives an error within milliseconds on two or three nodes, and after 2 to 5 s on a larger network, because Freenet looks for it first. Making a box that exists merges the two.
- It has no setting to keep a box for ever, and following lasts only while the program is connected (read). `MAX_HOSTING_DISK`, in
  bytes, sets how much disk it may use.
- After a request to a delegate that failed, a connection gets no answer about the same delegate for a while (at first 0.1 s). Registering it ends that.
- When a page removes a delegate, the node says yes and does nothing. Only a program outside the browser can. **So a test outside the browser does not show
  what a page can do**: this one passed, and the page failed.
- After a restart, a node with 1,001 kept boxes had come back to a third of its subscriptions after 1 minute, and to two thirds after 2.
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
- Never open "the 13th thread" of the front page: tests add threads. Take one from `links`. And a test that logs in at the other node must log out there.
- `unshare -rn` gives a board its own network, so boards with the same ports run side by side. In there, `tc` with `netem` can delay the nodes.
- `par.sh` can fail in the step "Doc-tests" of `freechan-tools`, because the packages build at the same time. Run that package alone then.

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

12. **The way in. This is next.** Keys are made in the browser already, but "New ID" still says "Send this line to the person who invited you." It should lead to the board's room on River, with the whole line `/skellybot sign ssh-ed25519 ...`
    ready to copy, and say to come under a fresh name, because whoever reads the room can tie that name to the key. To settle with the user, one question at a time, before any code:
    - Where the board keeps the link. `board.json` is a candidate, because it goes into the webUI and not into a contract. What does the page say for a board without a room?
    - **The ten keys a day.** In an open room one person can use them all up, and somebody who was just banned can get a new one. The user finds this fine for testchan, and wants to talk about it before the launch.

    Known about the link (read in River's source, and used once by a stranger): it is `https://freenet.org/open#<River's address>/?room=<ID of the room>`, the same for everybody, and has no date on which it ends. "Room details" shows it. A newcomer
    solves a small puzzle and keeps their newest two messages. All newcomers together have 10 messages, and at most 8 of them fit in. The description of testchan's room has the steps for a friend, so its words and those of the page should agree.
    The webUI must be published once more, by the user. Neither the contracts nor the delegates may change for this.
16. **Faster posting: done**, see above. What is left of the time on the real network is Freenet's own work of making boxes, 0.2 to 7 s each, by chance: the program of 0.5 MB goes along (assumed to be the reason).
    When we change a box that a node does not have, Freenet first looks for it on the network, for up to 15 s (`ORIGINATOR_AUTO_FETCH_WAIT`). This still happens for the first thread under a tag.
17. **The admin's help against floods.** `freechan-admin` should find posts with dates in the future, to ban their members, and send the
    notes that were pushed out to the front page again. No new limits for members without asking.
21. **A vanity address for the webUI.** The address of the real board shall start with a word that the user chose, in any mix of capitals. Ask them for it, and never write it
    here or in `freevain`. **The part in freechan is done**, see above. **`freevain` is ready too**, in `~/.local/gits/freevain`. What is left is the search itself, at the launch. Its `README.md` says how. It is public, so it does
    not mention this board. It searches on the user's NVIDIA card, and only counts up a public number of 8 bytes, so it never handles a secret key. A test in `contracts/freechan-page/tests/page.rs` has the
    same three addresses as its handoff, so both count in the same way. If it fails, our own simple search needs about 9 hours on 8 processors for the user's word (calculated from a measured speed).
    Members compare the word, with its capitals, and the five characters after it: about 790 years for 1,000 cards at a guessed billion tries a second each (calculated).
18. **Launch.** Final build, real keys, the search for the number, publish. This is a new board with new addresses, and trial posts do not come along.

After the launch:

13. **The read-only website**, for readers without Freenet: plain HTML and CSS, without JavaScript, so it also works in Tor Browser at its
    strictest setting. Discuss with the user where its pages come from: no program of ours runs beside a node any more. Then our web
    server must stop passing pages from the node; see the private notes.
19. **Skellybot. Only signing: done**, see above. It runs. What is left is a payment in Monero for each signature, with a wallet that can only view, and a promo code as an optional field of `sign`.
    Everyone in the room can read a code, so one that works many times is soon known to all. `docs/keys.md`, "How people get in". Older idea: a separate address whose view key is public, so that anyone can check what
    came in. The user watches the room and bans false bots by hand.
20. **A client for Emacs.** The user wants to write `freechan.el`. Give it a small command-line program on the shared client code that
    prints JSON, as `riverctl` does for River.
    It also saves the threads outside Freenet, under `~/freechan/<name of the board>/threads/`, as mbsync does with mail. If it saves the signed
    records and not only the text, anyone can put a lost thread back from there, without a key.

Two things about full pages, which a move to new contracts can still change after the launch (read, not tried):

- **How many notes a page may hold**, now up to 4,000. A full front page takes 1.3 s to check with few authors, and 3.0 s when all notes have different ones (measured on a Core Ultra 7 155H).
  Freenet stops a check after 5 s, so a slow computer may refuse such a page. The user has a Raspberry Pi 4, and says that this is not crucial. Measure there before the page gets full.
- **Shorter names of the fields in each note.** They take about 100 bytes a note, so up to 0.4 MB of a full page (counted, not measured). This makes pages smaller, but does not make posting
  faster. The names are not part of what is signed, so it does not have to come before the launch, as we once thought.

## Decided by the user

What the documents do not say already.

- The keys: the launch gets new ones, not those of the trial. The three stay separate. The real board gets an online qube of its own.
  The real keys stay offline, and no agent sees them. The user alone moderates.
- Anyone who pays gets a key, without an invitation. About 5 dollars keeps most disruptors out. No blind signatures, no Ghost Keys.
- Where Freenet's own apps have a way of doing something, follow it, judging case by case.
- Rely on tools that others maintain, and use few of them. Our own way only where nothing exists.
- Moving a board works as in River.
- For a program that gets a box and its changes from a node, say "subscribe", as Freenet does, not "follow". Older texts and the code still say "follow".
- The look: as close to sofiechan as we can. What differs: our logo, tags written as `/ general / craft /`, "12 posts" with the first
  post counted, a list of all tags below the threads, a slightly darker grey, and no sign for "connected". The buttons to vote are
  disabled on one's own posts.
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
- Do not repair what is rare, loses nothing and needs more code. A mistake of the member is not our problem.
- A SkeletonKey is one thing: the secret key with the certificate below it, in one text.
- The dates are aims, not deadlines. Do the work well, and see when it is ready.

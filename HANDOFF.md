# Handoff

Written on commit: 70dd5b6
Date: 2 January 2027
Branch: claude/build-profile-pages

**Profile pages are built, and the user has published them on testchan**, the trial board on the real Freenet. They looked at it and were content.

The order from here. **Everything shall be ready by 10 January, and the launch is meant for 11 January.** One topic per session, and short sessions.

1. **Next session: payment in Monero** (19), then tried on testchan for some days with small real amounts. The launch needs it. Most of it is decided, see "What is decided about payments". One question at a time for the rest, before any code.
2. **The read-only website** (13). It may slip without delaying the launch.
3. **Help against floods** (17).
4. **The Emacs client** (20). It may slip too.
5. **The launch** (18). `freevain` is ready for its search, and `contracts/built/page.wasm` is final. The real page key comes from the user.

Some time later: move testchan to new contracts on purpose, to try it with real members. And a small session to make the code leaner, see below.

Not tried on the real network: a move of a board that has posts to new contracts, a phone, and Safari. The user's node here is at Freenet 1.0.3, and our tests used 1.0.2 and older.

## To make leaner, in a session of its own

The user likes to pursue every chance to make the code smaller. The reviewer of the profile pages found these places (read, not tried):

- `client/src/keep.rs`: the trait `Chosen` has two implementations that are the same, and only gives the ID for the delegates of files, which the box of a member never has. In `webui/src/keep.rs`, `Choice`, `work` and `work_on` describe the same choice once more.
  Giving the ID as an argument would remove the trait. The ID itself must stay the same for threads, or what people keep is forgotten.
- `webui/src/reader.rs`: `follow` removes what is still `Reading` in two places with the same code, for threads and for members. `expect` turns `Missing` into `Reading` twice, for lists and for members. One small function for each would do.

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

In long explanations the user gets lost, above all when their attention is divided: say it shortly, and one thing at a time. For links to their node, write `http://127.0.0.1:7509/`, not `localhost`.

## What is decided about payments (19)

The user talked these points through on 1 January and **does not want to repeat them**. State them as decided, and go on:

- On the real board the bot issues keys only for a payment. The user gives free keys to friends with their own issuer key, with `freechan-admin certify`.
- **One way to write a date in all records:** Unix seconds of midnight in UTC, the same number as in the certificate, such as `1798675200`. It replaces the day number in the bot's `signed`, and `2026-12-31` in `issued`. The certificate stays as it is, so no contract changes.
- **`freechan-admin certify` keeps each certificate**, and prints the same one when the same key comes again. Today it refuses. Then the bot may not need a file `signed` of its own.
- Exchanges are not in the threat model: whoever pays straight from one accepts that link.
- Wrong clocks are accepted, because they do almost no harm. Monero as a clock is not built in. Look at it once more when the bot talks to Monero anyway, and only if it costs almost nothing.
- As little of our own as possible: formats and pieces that existing tools read. In the user's words: "Simplify. Simplify. Simplify."

- skellybot also takes `/skellybot ssh-ed25519 AAAA...`, without the word `sign`. The old form goes on working. `claudia` has promised it for the next update of the bot. It waits for this session, so that the user updates the Pi only once.

To settle there, one question at a time, before any code: whether the paid bot needs a limit for each day (testchan keeps its ten), what it keeps about payments, that nobody pays twice for the same key, and the promo codes.

## What the last sessions did

The long version is in `git show 759aa96:HANDOFF.md`, `git show fb72ee0:HANDOFF.md` and `git show 478a032:HANDOFF.md`, and of everything before 31 December in `git show 85321f2:HANDOFF.md`. **What is "left alone" here stays that way, also for the launch. Do not bring it up again.**

**Profile pages** (2 January). `docs/design.md`, "The page of a member", says how they work, and the messages of the five commits say why. What they do not say:

- Decided by the user: the whole name is the link, a box holds 1,000 threads and 1,000 replies, no post waits for it, "Keep" keeps it only after a click, and there are no buttons to judge a member. The list of threads shows only what the member wrote, without the replies of others below.
  The webUI fills the box of the logged-in member in the background, and the user accepted what that costs.
- Accepted: an entry can lead to a thread that nobody keeps any more. Somebody with a changed client can leave a post off the front page, and then it is missing here too.
- What helped the user with "Keep" on that page is the picture of a library catalogue: it keeps the cards, not the books.
- **`freechan-admin` must be built again wherever an older one saves `board.json`**: an older one drops the field `profile`. The one in `~/freechan-admin/programs` is new.
- An older fault came to light: a page could miss all new posts and votes of a thread that was opened while the front page still loaded. Repaired, and no longer seen in 216 tries that provoke it.
- Tested: 217 Rust tests, all 86 browser tests on private networks with Freenet 1.0.2, and a board made by the older code that gets the new box with the same commands. Not tried in Firefox. A fresh agent reviewed it, and what it found is repaired, except the places above.

**The first impressions** (2 January). The messages of the seven commits say what changed and why. What they do not say:

- **The rule for texts:** the webUI shows plain text as it was written, and the writer formats it. No markdown, no org-mode, no footnotes. The exceptions: lines with `>` are green, `>>` numbers are short links, and web addresses are links. A table goes in as a picture.
- The buttons at the upper right are `Live:on`, `New ID`, `Import ID`, `Export ID` and `Logout`. This replaces the lowercase ones. "Export ID" has its space because the login delegate, which must not change, says it in this way.
- Members do not invent tags. They ask for one in a thread under `meta`, which the user may start, and the user adds it with `freechan-admin tags`.
- The lobby needs no program: River holds only a few newcomers at once. Switching "Anyone can join" off and on puts all of them out, and lifts the bans on newcomers. `skellybot` is a full member and stays (tried by the user).
- The logo on the tab is freechan's, the same for every board. There is no setting for it.
- Tested: 171 Rust tests, all 76 browser tests on private networks with Freenet 1.0.2, and the new things in a real Firefox. A fresh agent reviewed it and found four real faults, which are repaired, each with a test.
- Left alone: the box of a post that others voted down shows only its first letters, also when the reader has opened the post. Whoever quotes a whole post with 10 `>>` numbers must take one out, because 10 is the limit.

**The way in** (1 and 2 January). `freechan-admin room` sets the field `room` of `board.json`. It takes only the public link of a room, and no invitation, which is a secret. Without a room, "New ID" says to send the line to the admin.

- The public link goes to a page on the web, whose big button leads to a shared demo computer (read in its source). So the webUI turns it into the same place on the reader's own node. The user wants it that way.
- River asks for a display name only after the first message, and suggests a random one (read in its source).
- Left alone: an older `freechan-admin` drops the room when it saves `board.json`. No browser test covers a board without a room, which was only looked at in pictures.

**Skellybot on the Pi** (31 December and 1 January). In a repository of its own, `~/.local/gits/skellybot`, whose `README.md` says how to set it up and what it answers.

- It has a system account of its own, and a second one, `riverctl-builder`, builds the newest `riverctl` once a day. A fault in Linux itself is not in the user's threat model. Nobody logs in to freechan or River through the node of the Pi.
- The room has "Anyone can join", one public link for everybody, and is not listed in "Discover". The real board shall have the same.
- It looks every 10 s. River's stream can go silent, so the looks are enough and the stream is not used.
- At most ten new keys a day, for everybody together. The same key again gets the same certificate and does not count.
- To stop it for a night: `sudo systemctl stop skellybot`. It answers afterwards what was written meanwhile, as long as the room still has it.
- River saves the description of a room only when one clicks outside the field. It takes markdown, and at most 500 characters.
- Left alone: with a full disk or a power failure at the wrong moment, a key can be signed without its certificate being kept, and the bot then says to make a new one. Whoever writes `/skellybot` again and again gets an answer each time. The user bans such people by hand.

**Before that**, in short:

- A link for `ban` without the second part after `#/p/` means the first post, and hits whoever started the thread. The question names the member, so read it.
- A page loads a new version by itself unless something could be lost.
- `freechan-admin tags` does not make the pages of new tags, a post is not shown before Freenet has it, and nothing is sent again by itself.
- A page waits up to 2 minutes for each round while "Keep" looks for a file that nobody has. A name typed without any text, and the place in a long thread, are not kept when a page loads again.
- A webUI that is signed for one number is valid at every number of the same key, so each board needs a page key of its own. `docs/launch.md`, "Another address for the webUI".
- On a phone, a certificate that is pasted after the file was chosen can land inside the key. "Cancel" and a new try help. A sentence after the certificate that names its first word makes it "damaged".
- The admin bans impostors, and sees to floods and full threads. The limits for members stay: 100 replies in a thread, 200 notes on the front page. The user: "We shouldn't try to "algorithmize" good human governance."
- Carrying a key from an old login delegate to a new one is not built. After the first release, change that delegate only together with it.
- Whoever lost their SkeletonKey gets no help.
- A front page that stays open gets new posts, but no new votes, and its times stand still until something on the page changes.
- Claude posts on testchan as `claudia`, and says so openly. Each post needs the user's yes, also for the picture. They want a different picture each time.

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

## Keeping threads

`docs/design.md`, "Keeping the board", says how it works, what it cannot do, and what it costs. Decided by the user: a board should not depend on one server. **A thread lives as long as somebody is interested in it.** One that nobody keeps may
disappear. No page of the board lists old threads. Keeping a thread keeps everything in it, and only the button does it. The admin closes full threads.

Released as it is, and left alone for good:

- Letting go works only in part, until Freenet allows it: <https://github.com/freenet/freenet-core/issues/5600>. The button says so.
- Other Freenet apps that a member opens can find out which threads they keep (read, not tried).
- About four full threads with pictures fill the list of 4,096 subscriptions of a node. Beyond that, a thread must be opened once after a restart.
- A post can name a box of up to 50 MB that is not ours. It is loaded once by whoever keeps the thread, up to 8 at a time, and then refused for good.
- A file whose box is there but does not have the name in the post counts as "not found yet", and is asked for at each visit (assumed).
- For a program outside the browser, the owner in the settings is zeros. If a node takes connections from other computers, these can read and
  delete its notes (read). No such program exists yet.
- With a full disk, nobody can let go of a thread, because that begins with a mark in its note. The button says why, and shows the thread as kept.
- If a slow tab closes at the wrong moment while another one lets go, up to 8 files can stay kept that no note knows (read).

## The trial

The board is testchan, its short name `trial`, its folder `~/freechan-admin/testchan`, and its address is in the file `address` there. Its webUI is from `70dd5b6`, and it has had the box for members since the evening of 2 January. `~/freechan-admin/testchan.before-profiles` is a copy from before that, and can go when the user agrees. The link of its room is in `board.json`; do not write it here.

`wasm-bindgen` is not on the user's path, and `tools/build.sh page` stops without it. Use the copy that is here already, the same version:
`PATH=/home/user/freechan-work/webui-work/tools/bin:${PATH} /home/user/.local/gits/freechan/tools/build.sh page /home/user/freechan-admin/testchan`

Then the user runs `~/freechan-admin/programs/freechan-admin page ~/freechan-admin/testchan`. They are asked for a yes at each signature.
SkeletonKeys made by hand are only for those who cannot make their own. A stress test of the real network gets a board of its own, `stresschan`.

## On this computer, outside the repository

**All our work folders are in `~/freechan-work`.** New boards and builds go there too, and are deleted at the end of the session. Make no new folder directly in the home folder. The build output of the last session is deleted, so the first build takes some minutes.

- `~/freechan-private-notes.md`: what must not be public, with the state of our VPS and of the user's Raspberry Pi. Never copy it here.
- `~/freechan-admin`: `testchan`, the folder of the board; `programs`, whose `freechan-admin` was built on 2 January and knows the room and the profiles; and `skellybot-records`, copies of the list of keys that the bot
  signed, one folder for each copy. **`testchan` is the only record of what was signed and which webUI was the last**, so the user should keep a copy.
- `~/freechan-work/speed`: `bin` has Freenet 1.0.2. **`suite.sh <name> <projects>`** starts a fresh private board and runs a part of the browser tests: the whole set takes 5 minutes as four boards side by side, `reading login`, `keep live`, `writing`, and
  `node move`. It refuses a board that is there already. `GREP` takes single tests by name, `REPO` another clone, and `WORKERS` and `TARGET` are set from outside too. `in.sh <command>` runs something in a private network that stays. `timing.rs` and `slownet.sh` time new threads on slow private nodes.
- `~/freechan-work/webui-work`: `. env.sh` sets the paths, `par.sh <packages>` runs Rust tests side by side, and `commit.sh` commits what is staged in the way that `AGENTS.md` wants.
- `~/freechan-work/voting`: the tests of voting and of staying logged in. `break.py` takes checks out of the code to see whether tests notice. `ff.py` tries the login in a real Firefox.
- `~/freechan-work/keep`: `scale/` keeps a thread of any size with the real delegate. The boards `board` to `board9`, and `driver`, can go when the user agrees.
- `~/freechan-work/night2`: `ffnew.py` tries "New ID" in a real Firefox. `lab/` has the programs for slow networks and for the vanity addresses.
- `~/freechan-work/rehearsal`, the rehearsal of a move, and `~/freechan-work/node-work`, the source of Freenet 1.0.0 with networks of 5 and 14 nodes: keep them until after the trial.
- `~/freechan-claudia`: Claude's own SkeletonKey for testchan. `post.cjs` posts a thread there, and `reply.cjs` the replies that `replies/order` lists. Both use the webUI, and need `. ~/freechan-work/webui-work/env.sh` first. With `TRY=1`, `reply.cjs` runs on a private board. The pictures are in
  `~/Pictures/claudia/headshots`: keep them.
- `~/freechan-survey.md` and `~/freechan-work/survey-work`: keep them until the launch.
- Can go when the user agrees: after the trial `~/freechan-work/night`, after the launch `~/freechan-work/ssh-work` and `~/freechan-work/audit-work`.

Freenet runs here as a user service that updates itself, connected to the real network on port 7509. **Never test on that node**, and do not fetch pages from it either. Use copies of the programs, and give every test node its own `--ws-api-port`.
`~/.cargo/bin/freenet` is an older copy that riverjabber's tests use: leave it alone. This computer has 8 processors and 16 GB of memory. No step here can use `sudo`.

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
- When a test fails once, run it many times on `master` and on the new code, and then look for the cause. Twice that led to a real fault on 2 January, and never to a bad test.
- `tools/test-board.sh admin <folder> <command> ...` runs `freechan-admin` on a test board.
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
- **A bug in the delegate.** Members are logged out, or lose what they keep. So neither may change.

## Sessions that are left

The numbers are those of 25 December. Older notes may use others.

19. **Payment in Monero, and promo codes.** See "What is decided about payments" above. The bot has a wallet that can only view. Everyone in the room can read a promo code, so one that works many times is soon known to all.
    `docs/keys.md`, "How people get in". Older idea: a separate address whose view key is public, so that anyone can check what came in. The user watches the room and bans false bots by hand.
13. **The read-only website**, for readers without Freenet: plain HTML and CSS, without JavaScript, so it also works in Tor Browser at its strictest setting. Discuss with the user where its pages come from: no program of ours runs beside a node
    any more. Then our web server must stop passing pages from the node; see the private notes.
17. **The admin's help against floods.** `freechan-admin` should find posts with dates in the future, to ban their members, and send the
    notes that were pushed out to the front page again. No new limits for members without asking.
20. **A client for Emacs.** The user wants to write `freechan.el`. Give it a small command-line program on the shared client code that prints JSON, as `riverctl` does for River.
    It also saves the threads outside Freenet, under `~/freechan/<name of the board>/threads/`, as mbsync does with mail. If it saves the signed records and not only the text, anyone can put a lost thread back from there, without a key.
18. **Launch.** Final build, real keys, the search for the number, publish. This is a new board with new addresses, and trial posts do not come along. It needs a room and a bot of its own.
21. **A vanity address for the webUI.** The address of the real board shall start with a word that the user chose, in any mix of capitals. Ask them for it, and never write it
    here or in `freevain`. **The part in freechan is done**, see above. **`freevain` is ready too**, in `~/.local/gits/freevain`. What is left is the search itself, at the launch. Its `README.md` says how. It is public, so it does
    not mention this board. It searches on the user's NVIDIA card, and only counts up a public number of 8 bytes, so it never handles a secret key. A test in `contracts/freechan-page/tests/page.rs` has the
    same three addresses as its handoff, so both count in the same way. If it fails, our own simple search needs about 9 hours on 8 processors for the user's word (calculated from a measured speed).
    Members compare the word, with its capitals, and the five characters after it: about 790 years for 1,000 cards at a guessed billion tries a second each (calculated).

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
- The admin hides threads that somebody starts in another member's name.
- Prefer changes that make the design simpler.
- Commands for the user have full paths, show what they did, and do not change `PATH`.
- Explain formats with a small real example, and call things by one name: the *source* is the text we write; a *contract file* is the built
  rules; a *box* is a contract file with its settings and contents; a *list* is the front page or a tag page.
- Do not repair what is rare, loses nothing and needs more code. A mistake of the member is not our problem.
- A SkeletonKey is one thing: the secret key with the certificate below it, in one text.
- The dates are aims, not deadlines. Do the work well, and see when it is ready.

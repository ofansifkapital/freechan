# Handoff

Written on commit: 4ddfdf6
Date: 31 December 2026
Branch: claude/first-friend

Done: sessions 1 to 12, new posts by themselves (14), staying logged in (15), faster new threads (16), keeping threads, "New ID", the number beside the key of the webUI (21), the small faults, skellybot, only signing (19), and the first friend on testchan, played by the user.
**testchan, the trial board, has the webUI of commit c391c30 since the night of 30 December**, at the address that is new since that day. The user published it themselves. The old address shows the same
board, with its old webUI. The user has not told their friends the new address yet, as far as we know.

The order from here, as the user agreed on 30 December. Heavy work ends on 3 January.

1. **Next session: the user sets up skellybot on their Raspberry Pi**, a 4, with its `README.md`, so that friends can get their certificates from it. This needs a public room on River, an approval of the bot's issuer
   key, and testchan's webUI once more. It was built and tried on private networks only. "Skellybot, only signing" below says what to measure there.
2. Until 10 January, real friends use testchan. Only repairs and small changes. `freevain` gets ready.
3. **The launch** (18). Before it, `freevain` must work. What its search needs is final now: `contracts/built/page.wasm`. The real page key comes from the user.

Help against floods (17) comes before the launch if there is time, or after it. After the launch: 13, the payments of 19, 20, and the line "Send this line to the person who invited you." becomes a
link to our lobby on River.

Still not tried on the real network: a move of a board that has posts to new contracts, a phone, Safari, a Raspberry Pi, and a logged-in page that loads a new webUI by itself. The next new webUI shows the last one.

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

**The first friend** (31 December, `claude/first-friend`). The user played a friend on testchan, on the real network, and did every step themselves, in Firefox at two nodes. All of it worked, and no fault was found:

- The new address loads through their other node.
- A key made there with "New ID", saved as a file, certified by hand here, and brought back with "Import ID". The login stays after a reload.
- A reply, and a vote that was given, taken back and given again. The page that was open at the other node showed each by itself, without a reload.
- A second, spare key, made and certified at this node. It wrote a reply and voted, and then the user banned it. The ban reached all eight boxes. Its reply and its vote went from both pages, the
  other member's stayed, and the page refused its next reply with "This key is banned."

Times, as the user judged them: the reply and most votes came at once. Taking the vote back took nearly 10 s, once. We do not know why, and did not look further. The whole ban took about 60 s, with two threads and four tags.

Before the ban, Claude ran the same command up to its question on a copy of the board's folder without the `.agent` links, so that nothing could be signed. That is a good way to check a link. **A link without the second part after
`#/p/` means the first post, and a ban with it hits whoever started the thread.** The question names the member, so read it.

The banned key was logged out here, and the user deleted its file. No code changed. `docs/launch.md` no longer says that there is no `freechan-admin` for a Raspberry Pi.

**Skellybot, only signing** (31 December, in the night, while the user slept). It is in a repository of its own, `~/.local/gits/skellybot`. The user merged it into `master` there and
pushed it to their server and to GitHub. Its branches and remotes work as freechan's do. Its `README.md` says what it answers, and how to set it up. Here, only `tools/build.sh` changed: `tools` also builds `raspberry-pi/freechan-admin`. The one for a PC is the same file as before.

The user decided what it does. Claude chose the rest, and the user agreed to it on 31 December:

- It looks at the room every 10 seconds, instead of using River's stream of new messages, which can go silent without stopping (riverjabber found this). So it also answers what was written while it was off.
  **To check on the Pi:** a look does not subscribe to the room, and by Freenet's source only a subscription promises that the node's copy stays fresh. So measure there how long answers take, and what the looks cost
  the Pi. If answers come late, run `riverctl message stream --subscribe` beside the looks, as riverjabber does. The stream alone is not enough: the fault is still in the source of `riverctl` 0.2.37.
- A secret key gets the warning in any message, also without `/skellybot` in front.
- An answered message is never answered again, also after an edit. The help says to write a new one.
- If the bot lost a certificate, it says to make a new key. If it cannot sign, it says to tell the admin, and that key does not count.
- It does not say anything about a fresh name, because "all other messages: silence". The `README.md` says to put that in the description of the room.
- Its issuer key is in a file on the Pi, and an `ssh-agent` of its own loads it at each start.

Tested, with throwaway keys and on private networks only: 9 tests with stand-ins for `riverctl` and `freechan-admin`, which noticed each of 16 checks that were taken out. With the real programs, in a River
room between two nodes: `tests/river.sh`, also with the Pi's versions of all three programs in an emulator; twelve new keys on one day, of which two were told to try again tomorrow; and in a browser, a login with exactly
what the bot had written in the room, and a post. Both services, also when the key agent crashed or had no key at first. **Not tested: a real Raspberry Pi, the real network, and River's own page.**

A fresh agent found no way for a stranger to get an 11th key, to have something else signed, or to run a command. It found that the bot could stay off after the key agent had failed once, and that a room that takes no answers
cost everybody who was waiting their answer. Both are repaired, and the agent read the repairs too: now it costs one message every 10 seconds, and those people have to ask again. Left alone, and told to the user: if the disk is full or the power fails at the wrong moment, a key can be signed without its certificate being kept, and the
bot then says to make a new one; and whoever sends the public key of the admin gets "I cannot sign at the moment", which is a false alarm.

Left alone: somebody who writes `/skellybot` again and again gets an answer each time, and a River room keeps only its last 100 messages (by default). The user bans such people by hand.
**The small faults** (30 December, `claude/small-faults`). Went through every one with the user. **What this file still lists as "left alone" stays that way, also for the launch. Do not bring it up again.**
The user's measure: freechan stays small, and a mistake of a member who pastes too much is not our problem. Repaired:

- In "New ID", "I have saved it" unlocks only after a copy of the whole key, or a click on "Save as a file". One copied word was enough before.
- "Copy it by hand", where a browser refuses to copy. It said "Press Ctrl+C".
- **"Import ID" has one box, for the SkeletonKey: the secret key with the certificate below it.** "New ID" tells the member to put them together in one file. The second box is gone, and so is the window that offered
  the whole key after an import in two parts. The empty box shows the outline of both parts, which was the user's idea.
- Without a certificate, the page says to add it below the secret key, or else to ask for one. "Log out" asks for a copy with the certificate.
- A test notices now if the page follows a login elsewhere while a post is on its way.

Tested: 199 Rust tests and all 73 browser tests on private networks, and after the last two commits the client's Rust tests and the 15 browser tests of logging in. Contracts and delegates are the same files as before. A fresh agent
read the changes before those two commits, tried them in Firefox and in Chromium as a phone, and found no way to lose or leak a key. It asked for the clearer words. Left alone: on a phone, a certificate that is pasted after the file was
chosen can land inside the key, and the page calls the key damaged; "Cancel" and a new try help. No test covers "Copy it by hand".

The user published it, and once more after the last change, and saw both. The copy from before is `testchan.before-small-faults`.

**Faster new threads** (30 December, `claude/faster-threads`). The user answered seven questions, one at a time, before any code. Built:

- The box of a new thread is made at once, without a change that fails first (`make` in `client/src/moved.rs`).
- The picture and its preview go out at the same time, and the form says "Sending the file ..." and then "Sending the post ...". Freenet gives one answer when it is done, so there is no percentage.
  The file goes before the post, so that nobody finds a post without its video.
- The five buttons at the upper right are lowercase: `live:on`, `new-id`, `import-id`, `export-id`, `log-out`. **Only these.** Headings, sentences and documents keep "New ID" and the others, and so does
  the question of `skeletonkey-delegate`, which cannot change.
- A page loads a new version by itself also for a member who is logged in. It waits only while something could be lost. `docs/design.md`, "Moving to new contracts", lists what.

Decided against: `freechan-admin tags` does not make the pages of new tags, because the admin can start the first thread under each. A post is not shown before Freenet has it. Nothing is sent again by
itself when a node is busy: "Try again" does it, and the logs of the user's node from 27 to 30 December show nothing of ours that was refused for this.

Measured: a new thread with a picture on 14 private nodes with 50 ms of delay each way took 7.9, 5.3 and 8.0 s before, and 3.5, 0.7 and 3.6 s now. On the real network, once: 7.8 s, of which the files took 3.4 s. The
one before took 28 s, but it was the first under its tags.

Tested: 199 Rust tests, all 72 browser tests with Freenet 1.0.2, and contracts and delegates are the same files as before. A fresh agent found nothing that loses anything, and two small faults: after a refused
post an empty form held up the new version for ever, and a page could load while "Keep" was fetching files. Both are repaired, with a test that fails without each repair, and the agent read the repairs too.
Left alone: a page waits long while "Keep" looks for a file that nobody has, up to 2 minutes for each round. "Reload" works meanwhile. A name typed without any text, and the place in a long thread, are not kept.
"Live: off" goes back to on.

The user published it with three commands: a copy of the board's folder, `tools/build.sh page`, whose file had the same sha256 as one that was built elsewhere, and `freechan-admin page`. An open page of theirs counted
down and loaded it. Not seen on the real network: a page of a member who is logged in doing the same. It needs the next new webUI, because pages from before had the old rule.

**The number beside the key** (30 December, `claude/page-number`). `docs/launch.md`, "Starting a board", "What members compare" and "Another address for the webUI". Decided by the user:
the contract takes only a key together with a number, the number is in the text file `page.number`, and `freechan-admin` knows only this form.

Tested: 198 Rust tests, and all 72 browser tests with Freenet 1.0.2, on a private network. There a board also moved from testchan's old contract and program to a new address: the same threads at both,
replies travel both ways, and a login belongs to one address. A clean build gives the same four contract files, and `index`, `thread` and `reputation` are those from before.
A fresh agent read and tried the contract, and found nothing to change in it. It found three mistakes in the documents and in `freechan-admin`, which are repaired (`8ac3bc2`). Nobody else has read that repair.
Left alone: a webUI that is signed for one number is valid at every number of the same key. Harmless, says the review, but each board needs a page key of its own.

**Then the user moved testchan themselves**, one command at a time, with the number 0, and saw the thread and the tags at the new address. They do not want a word in testchan's address. "Keep" was not
tried there.

**"New ID" on testchan** (30 December). The user typed every command: a copy of the board's folder, `tools/build.sh page`, and `freechan-admin page`. The contracts, both delegates and
`board.json` in the new webUI are the same files as before, and the address stayed. The user's own node gives out exactly the file that was built. Their other node showed the new webUI too. There the user
made keys with "New ID" and "Another name", and saw the board as before.

**"New ID"** (`claude/new-id`). `docs/keys.md`, "The SkeletonKey", and `docs/launch.md`, "Letting members in". Decided by the user: people may make another key until they like the
name, and for now the page says "Send this line to the person who invited you." Making a key and writing it as a text is in `client/src/member.rs` now, for every client.
Whoever closed the window too early gets the line again: "Import ID" shows it when the certificate is missing. The delegate is the same.
Tested on private networks: 195 Rust tests, all 72 browser tests, and the steps in a real Firefox. `ssh-keygen` reads the new keys. After that came one more repair in the
client (`16a1edb`), with the client's Rust tests and the 14 browser tests of logging in. Not tested: the real network, a phone, Safari.
A fresh agent found no way for the key to leak, but whoever copied the public line lost the copied secret key. Now the member says "I have saved it" first, and the two are never
shown together. The same agent read the repair, and found it fit for members. It also found that a damaged secret key showed the line of another one: repaired in `16a1edb`, which nobody
else has read. Left alone: a sentence after the certificate that names its first word makes it "damaged".

**Impostors** (`claude/impostors`): the admin bans them. In `docs/launch.md`, "The admin's duties".

**`freechan-annals` is gone** (`claude/remove-annals`). Contracts, delegates and the webUI build to the same files as before, byte for byte. A fresh agent
found nothing serious. Two facts about Freenet had gone from `docs/design.md` with it, and are back. The browser tests were not run again for this, because the webUI is the same file.

**testchan's move** (29 December, evening). First on a private board of three nodes, made with testchan's own programs and contracts, then on the real network with exactly the
same files. The user typed every command of the real one, with `docs/launch.md` as the guide. The address stayed, and the user's other node, which is on the real network by
itself, loaded the new webUI without a click and showed the four tags. The new front page box was there a few minutes later, and nobody had sent it by hand: an open page carries it.

In the rehearsal, threads, a picture, a closed thread and a ban came along, also a reply that was written in the old page after the move. Pages that could not see the old
boxes showed that the new ones hold all this. A thread that nobody had opened came along when somebody did. Logging in, voting and "Keep" worked, and afterwards `tags`,
`certify` and `ban` did too. The ban deleted replies from before and after the move. No fault was found in the programs. The guide lacked some steps. A fresh agent
read the new text, and found four more gaps, which are repaired.

**The first post on the real network.** Claude posts on testchan as `claudia`, which the post says openly. The user certified that key. The thread "Magic numbers of freechan" also
explains the button "Keep". Sending it with a picture took 28 s: 16 says why. The user's other node showed it, and keeps it now.

Seen by the user, and left as it is: a front page that stays open gets new posts, but no new votes, and its times ("7m ago") stand still until
something on the page changes.

**Shell variables in braces.** Both scripts in `tools/` follow the user's rule now. They make the same files as before.

**Voting** (`claude/voting`). `docs/design.md`, "Voting", says how it works and what it costs. The user chose the weights (formula A),
tried the buttons in Firefox too, and likes them. A fresh review found no fault in the contracts, five in the client and one missing
step in the move instructions. All are repaired, each with a test that fails without the repair.

**Full threads.** A thread with 500 posts says so and has no form, until the admin closes it. A box cannot close itself for good, because two copies can each get another last reply.

**The admin's duties**, in `docs/launch.md`. The user, on 28 December: "We shouldn't try to "algorithmize" good human governance."
Noticing floods, banning, raising the price or stopping to issue keys is a person's work. So the limits for each member stay as they
are: 100 replies in a thread, 200 notes on the front page.

**Staying logged in** (`claude/delegate`). `docs/keys.md`, "Staying logged in". Built as decided. The delegate is called `skeletonkey-delegate` now. **A
change of `delegates/built/skeletonkey-delegate.wasm` logs everyone out**, and carrying a key from an old delegate to a new one is not built. After the
first release, change it only together with that.

Four fresh reviews found no way to get the key out without the member's yes. The first two found that "Import ID" and "Log out" could
throw away the key of another member who had logged in in another tab. The delegate now refuses both, and the fourth review found
nothing that should change in it before the first release. What was repaired has tests that notice when the repair is gone. Two small
repairs came after the last review, and nobody else has read them: `5098639`, a hidden post shows no nickname, and the commit "a slow
first ballot does not replace the next one".

**A rehearsal of the trial**, on three private nodes, with the words of `docs/launch.md`: publishing from `master`, certifying, writing at two
nodes, banning, closing, and then the first move to `claude/delegate`. All of it worked, and the
address stayed the same. It used `d31ffcb`, without the last repairs. `~/freechan-admin/programs` is byte for byte what `master` builds. Not tried yet: `cargo install` in step 1,
and our VPS.

The user tried staying logged in on 28 December, before the second review: all steps worked, and they like it. Unsent text that is lost when a node restarts is not our concern.

**A key is certified only once.** `freechan-admin certify` refuses a key that this issuer has admitted already. A second certificate is
the admin's error, says the user, and whoever lost their SkeletonKey gets no help. In the boxes the older of two certificates still
counts, so that all copies agree; the user agreed to keep that. testchan's programs refuse too.

In a real Firefox (153, without a screen) importing, exporting, signing and logging out work. There we also found that after a move, a
reply to one's own thread could fail for good. It came from the archive. The repair, `05c77fa`, went with it: no other box needs it (read, and tested for a tag page).

Tested, on private networks with Freenet 1.0.0 only: 183 Rust tests and all 67 browser tests, in one run on a new board;
`fdev verify-merge` on
327 sets of copies; a board made with exactly `contracts/built` moved to the contracts with voting, and its threads, votes and bans
came along. Not tested: a Raspberry Pi and Safari.
After the archive and the profiles were removed: 169 Rust tests, all 66 browser tests, and `fdev verify-merge` on 70 sets of front and tag pages.

A fresh agent reviewed these two removals. It found that a ban could miss a thread for good, and that the webUI then showed the replies of
the banned member, on a board that never moved. Repaired, with a test in Rust and one in the browser that fail without the repair. After the repairs: 170 Rust tests, all 67 browser tests, and
`fdev verify-merge` on 239 sets of copies of all three boxes. **The repair itself was not reviewed.**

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

1. Done on 27 December. Each signature opens a connection of its own, so Qubes asks each time: `members 10` asks ten times.
2. Done on 28 December. The board is testchan, its short name `trial`, its folder `~/freechan-admin/testchan`. Friends make their own keys, so
   SkeletonKeys are only for those who cannot.
3. Done on 29 December, with the move on the same evening, and a new address on 30 December. The address is in the file `address` in that folder.
4. The rest is in "The order from here". The comparison of the VPS with the Raspberry Pi is dropped.

A stress test of the real network gets a board of its own, `stresschan`.

## On this computer, outside the repository

**All our work folders are in `~/freechan-work`** since the evening of 30 December. New boards and builds go there too, and are deleted at the end of the session. Make no new folder directly in
the home folder. What old builds left there was deleted with the user's yes, except `keep/target` and `night2/lab/target`, so other tools need a build first. The paths in the scripts were changed too, but not every script was run again.

- `~/freechan-private-notes.md`: what must not be public, with the state of our VPS and of the user's Raspberry Pi. Never copy it here.
- `~/freechan-admin`: `testchan`, the folder of the board, and `programs`, whose `freechan-admin` was built on 30 December from `8ac3bc2`. It need not be built again for the last two sessions. `testchan.before-faster-threads` and `testchan.before-small-faults` are copies from before the last two sessions, and can go when the user agrees. **`testchan` is the only record of what was signed and which webUI was
  the last**, so the user should keep a copy. `freechan_test` is the folder of the old address, and only `programs.before-number` can publish there. Never admit or ban from that folder.
  The secret keys are in the user's vault. The forwarders of these keys were
  started by hand, so they are gone after a restart: put them into `rc.local` then.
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
- `~/freechan-work/skellybot/raspberry-pi`: the three programs for the Pi, `skellybot`, `freechan-admin` and `riverctl` 0.2.38, ready to copy. River publishes no `riverctl` for it, so we built that from its source on
  crates.io. Can go when the bot runs.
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

12. **Keys made in the browser: done**, but for the link to our lobby room on River, where the user or a bot signs the key. The page must then say to join under a fresh name, because
    whoever reads the room can tie that name to the key. Find out: how River's invitation links with a proof of work behave, whether they expire, and
    where the board keeps the link.
16. **Faster posting: done**, see above. What is left of the time on the real network is Freenet's own work of making boxes, 0.2 to 7 s each, by chance: the program of 0.5 MB goes along (assumed to be the reason).
    When we change a box that a node does not have, Freenet first looks for it on the network, for up to 15 s (`ORIGINATOR_AUTO_FETCH_WAIT`). This still happens for the first thread under a tag.
17. **The admin's help against floods.** `freechan-admin` should find posts with dates in the future, to ban their members, and send the
    notes that were pushed out to the front page again. No new limits for members without asking.
21. **A vanity address for the webUI.** The address of the real board shall start with a word that the user chose, in any mix of capitals. Ask them for it, and never write it
    here or in `freevain`. **The part in freechan is done**, see above. What is left is the search: `freevain`, in `~/.local/gits/freevain`, whose `HANDOFF.md` says what to do there. It is public, so it does
    not mention this board. It searches on the user's NVIDIA card, and only counts up a public number of 8 bytes, so it never handles a secret key. A test in `contracts/freechan-page/tests/page.rs` has the
    same three addresses as its handoff, so both count in the same way. If it fails, our own simple search needs about 9 hours on 8 processors for the user's word (calculated from a measured speed).
    Members compare the word, with its capitals, and the five characters after it: about 790 years for 1,000 cards at a guessed billion tries a second each (calculated).
18. **Launch.** Final build, real keys, the search for the number, publish. This is a new board with new addresses, and trial posts do not come along.

After the launch:

13. **The read-only website**, for readers without Freenet: plain HTML and CSS, without JavaScript, so it also works in Tor Browser at its
    strictest setting. Discuss with the user where its pages come from: no program of ours runs beside a node any more. Then our web
    server must stop passing pages from the node; see the private notes.
19. **Skellybot. Only signing: done**, see above. What is left is to set it up, and later a payment in Monero for each signature, with a wallet that can only view, and a promo code as an optional field of `sign`.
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
- "Get SkeletonKey" waits for the bot.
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

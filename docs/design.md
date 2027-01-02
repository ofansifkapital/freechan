# How freechan works

What the contracts do today, and why. Read in the source on 28 December 2026, unless it
says otherwise. Whoever changes the code changes this document in the same branch. What
we plan to change is in `HANDOFF.md`.

## Boxes

Everything on a board is kept in contracts. Picture a contract as a box with two
compartments: the rules, which are a program, and the contents. A box also has settings,
fixed when it is made. Its address is a hash of the rules and the settings, so a change to
either gives a new box.

| Box | One for each | Contents |
| --- | --- | --- |
| `freechan-thread-shard` | thread | first post, replies, a ballot of each member who voted on them, notes of posts elsewhere that quote them, bans, hidden posts, whether it is closed |
| `freechan-index` | board, and tag | a note of each post, bans, and hidden posts; on the front page also the tags of the board |
| `freechan-profile` | member | a note of each of their newest posts, bans, and hidden posts |
| `freechan-reputation` | board | a ballot of each member about the other members, and bans |
| `freechan-page` | board | the webUI, with a version; the highest wins |
| `client/file-contract.wasm`, not ours | file, and preview | the file |

The front page and the tag pages share one program. A setting tells them apart.

Any computer on Freenet may hold a copy of a box. The rules run on each of them and refuse
what is not allowed. A client can lie, so a check that only a client makes protects nobody.

## Keys

`docs/keys.md` says who has which key, how the signatures and certificates of OpenSSH work, and why.
In the code:

- `common/src/ssh.rs` rebuilds what OpenSSH signs, and checks it. `common/src/lib.rs` checks the whole
  chain: the admin approved the issuer, the issuer admitted the member, the member signed the post.
- The settings of every box name the **admin key**, and those of the webUI's box the **page key**, with a
  number that only gives it another address. The files need no key. Each post and ballot carries the approval of its **issuer** and the certificate of its
  author, so a box can check it by itself, every time.
- A signature is made for one purpose (its namespace) and for one board. Used for another, it is false.
- `freechan-admin` never sees the keys of the board. It asks one agent for each (`tools/src/agent.rs`), and
  checks what comes back. `docs/launch.md` says how to use it.

The webUI has a contract of our own, because the one that comes with Freenet wants a signature over the
whole webUI, and an agent takes at most 256 KB (tested). Ours has the signature over a hash. It keeps
Freenet's format for websites, so a node serves it in the same way. **It must never change after the
launch**, or everyone needs a new address.

A **SkeletonKey** is the member key with its certificate, as a text that `ssh-keygen` reads too. "New ID" makes the key.
"Import ID" takes it and "Export ID" gives it back. In between, `skeletonkey-delegate` (`delegates/`) keeps it in the member's
own node and signs. `docs/keys.md`, "Staying logged in", says what that protects from and what not. The page itself knows only the certificate. It asks the
delegate who is logged in when it opens, and again whenever the member comes back to the tab, because another tab may have
logged in or out. `client/src/delegate.rs` does the talking. A client that has the key itself, or an agent for it, signs with the
same code: both are a `Signer` (`client/src/member.rs`).

## Names

Every member has a name that is worked out from their public key, so no box holds it: a word,
then six characters, as in `qaanguuthroth.c1597a`. There are several million words, some more common
than others, so two members can get the same one, and the six characters tell them apart.

Both come out of a slow hash (Argon2id, 1 MiB, two passes; 1 to 2 ms in a browser). To find
a key with a given word, one processor needs from a quarter of an hour to several hours. For
the six characters too, it needs hundreds to thousands of years (calculated). **Any change to
`client/src/name.rs` renames everyone.**

A member can also choose a name, of 1 to 24 characters, only `a` to `z` and `_`. It is part of
each signed post, so nobody can forge it, and a new name counts from the next post on. Two
members may choose the same one. So a client must always show the other name with it, as in
`some_name (qaanguuthroth.c1597a)`. The certificate also says since when the member has the key.

## Posts and notes

A **note** is a signed post without its text. The author does not sign the text itself, but a hash
of it, together with its first 200 bytes and everything else: the chosen name, thread, date, title,
tags, attachment, and the posts that it quotes. So the signature also proves the note, and nobody
can make a false one. The front page and the tag pages hold notes. A thread holds the
notes of posts elsewhere that quote its own.

A post's ID is the BLAKE3 hash of the bytes its author signed, without the key of the board and the certificate. In a
reply, these include the ID of its thread, so nobody can copy an honest reply into another thread. A
box works out the ID of each post and does not take it from the sender. A thread's ID is the ID of
its first post, and is in the settings of its box, so the first post can never be replaced.

A note proves that a member wrote the post, not that the thread still has it.

## Merging

Copies of a box change separately and then merge. Once two copies have met, they must hold
the same, and meeting again must change nothing. The way to get there is to decide
everything by fixed rules that look only at the records, never at which came first.

Every box but the files takes every change in three steps, whether it is a single record, a
whole copy or a new box. `common/src/v2/contents.rs` holds the steps, and each contract its own
rules:

1. **Check** each record by itself: its signature, its certificate and approval, and that it is filed in
   its own place. One forged record refuses the whole delivery.
2. **Add** the records. Where two are about the same thing, the newer one wins, and between two
   equally new ones the one with the smaller bytes. Ballots have one more rule, see "Voting".
3. **Settle**: leave out what the bans, the closing and the limits do not allow. This
   refuses nothing, so an unwanted record never keeps the others out.

To find out where two copies differ, one sends a summary: its records in up to 256 groups, and
a hash of each group. The other sends its records of the groups that differ. So one new note
on a full front page of 2.4 MB costs only a few KB.

What is left out is gone, unless some copy still has it. For example, a reply that found the
thread full does not come back when a ban makes room.

The date of a post comes from its author, who can lie. So nothing may depend on whether a
post was written before or after a ban or a closing:

- A ban is permanent, and removes everything that the member did, except the first posts of their
  threads, because the threads hang on them. The front page and the tag pages list such a thread
  only while others have replies in it. A ban names no box, so the same record is valid in all of
  them. `freechan-admin` delivers it to the lists, to every thread that it knows of, and to
  the reputation box; in a thread that starts later, the member can still write.
- An issuer can be banned like a member, after its key was stolen. The ban names the members to keep, and
  everyone else whom that issuer admitted is out. The newest such ban counts, so the list can be corrected.
  `freechan-admin` always sends the newest that it knows, because what an older one deletes does not come
  back.
  A client brings the bans of the front page to every box that it writes to, because a new box knows of none.
- Closing a thread names the replies that stay. Votes go on.
- A full thread keeps the replies with the oldest dates. With false dates, someone can push
  out newer replies for good. The limit for each member keeps that to 100 a key. A box cannot close itself: two copies can
  each get another last reply, and nobody can prove which came first. So the admin, who sees in the webUI that a
  thread is full, closes it.
- A full front page keeps the notes with the newest dates, and the first posts of their
  threads. No contract can tell a date in the future, because it may not read the clock. A
  client counts such a date as the oldest. But ten keys with such dates can fill the page and
  push out everything else, until they are banned. The threads themselves are not harmed.
- Hiding a post adds a signed record. In its thread the post stays, and clients do not show
  it. Everywhere else its note goes, from the box of a member when somebody opens their page.
- Quotes stay only while the post that they are about is there, and the note of a reply only while
  the note of its thread is.
- The admin signs all tags of the board as one list, and the newest list counts. Anyone can
  write another tag in a post. Clients do not show it.

A sender is not told when a record is left out. A client must read the thread again to see
whether its post is there.

## Voting

A member votes for a post ("good post") or against it ("junk"). `client/src/vote.rs` does all of this,
for every client:

- **A ballot for each thread.** It holds all votes of one member in that thread, under one signature, which
  also names the thread. A new vote replaces the whole ballot. So a check costs one signature for each member,
  however many votes they give. If a member votes in two programs at the same moment, only the newer ballot counts.
- **A ballot in the reputation box**, one for each member of the board. Each line names another member, with how
  many votes for and against their posts the voter has given. When a ballot is full, the line with the fewest
  votes makes way. Nobody can have a line about themselves.
- **What a vote weighs.** From each line only the side with more votes counts, as one member for or against,
  so a false count gains nothing. A vote weighs 1. When at least 5 more members like than dislike the voter's
  posts it weighs 2, and from 20 it weighs 3. This also changes votes that were given before. No contract knows
  about weights, so a new webUI can change them.
- **What the numbers do.** A post starts folded when its votes against weigh at least 5 more than those for it,
  and always for a member who voted against it. One click opens it. A list shows the best reply of a thread and
  the newest. If no reply has more for it than against it, or the best is also the newest, it shows the two newest.

Rules that hold in both boxes:

- Of two ballots of one member, the one with the older certificate counts, and then the newer one. Otherwise a
  full box would depend on the order of arrival. Of too many ballots, those of the members who joined first stay,
  because the issuer signs that day and nobody can lie about it.
- A ballot from which all votes were taken back stays, empty. Without it, an old copy would bring them back.
- Votes about a post that is not in the thread, and about the voter's own, stay on the ballot, because its
  signature covers all of it. Clients skip them.

**Sending a vote.** First the thread: read the ballot there, change one line, send it. Then the reputation box, with what
that changed. If the second step fails, the webUI tries again, and then once more with the next vote. A connection can break
when a ballot has arrived and its answer has not, so `Tally` remembers what went out last. In three cases a count
stays wrong by one, because an answer was lost and then
- the page closes or loads again, or the member logs out;
- the member votes in another tab before this one tries again;
- the thread has the vote, and the member never clicks on that post again.

It also stays wrong when five tries have failed and the page then loads a new version, which it may do by itself.

The votes in the threads are right all the same. Only the weight of a member comes from these counts, and there each voter
counts once, however often they voted.

A member can replace their own ballot as often as they like. Nothing grows, but every copy has to take each one. A contract has
no clock, so it cannot limit this. The remedy is a ban.

The webUI follows no box for this. It reads the reputation box when it opens, and again after 10 minutes at the
earliest. Until it has it, every vote weighs 1. For a list it reads the threads on the page once.

Measured on this computer with Freenet 1.0.0. A completely full thread has 500 posts, 1,000 ballots with 100 votes
each, and 1,000 quotes:

| | size | one check by a node | one more vote |
| --- | --- | --- | --- |
| full thread, posts of 400 bytes | 6.1 MB | 1.3 to 1.5 s | 0.7 to 0.8 s, the first 2 s |
| full thread, posts of 16 KiB | 14.1 MB | 1.4 to 1.5 s | 1 to 1.1 s, the first 2.6 s |
| full reputation box | 4.5 MB | 0.9 s, with a throwaway contract | not measured |

To store the full thread took 5 s in all, because the contents also go to the other node. With the full reputation box,
the first page kept the browser busy about 1 s longer (one run each, and they vary). Not measured: a Raspberry Pi and the real network.

## Magic numbers

Every number that we picked as well as we could foresee, with its name in the code. None of them is
a law of nature. Whoever adds or changes one does so here too. An empty reason means that the number
seemed sensible and nobody has tested another.

**In the contracts.** A change moves the board to new addresses, so settle these before the launch.

| What | Number | Name | Why |
| --- | --- | --- | --- |
| Text of a post | 16 KiB | `MAX_POST_TEXT` | |
| Start of the text in a note | 200 bytes | `MAX_START` | enough for the lists |
| Title | 256 bytes | `MAX_TITLE_V2` | |
| Tags of a first post | 1 to 8 | `MAX_TAGS_V2` | |
| Tag | 32 bytes: `a` to `z`, digits and `-` | `MAX_TAG_LEN` | |
| Chosen name | 24 characters: `a` to `z` and `_` | `MAX_NICKNAME` | decided by the user |
| Name of a file | 64 bytes | `MAX_FILE_NAME` | |
| Posts that one post quotes | 10 | `MAX_POST_REFS` | |
| Reason for a ban or for hiding | 256 bytes | `MAX_REASON` | |
| Posts in a thread | 500, the first included | `MAX_POSTS` | decided by the user |
| Replies by one member in a thread | 100 | `MAX_REPLIES_PER_AUTHOR` | decided by the user; limits what one key can push out |
| Quotes by one member in a thread | 32 | `MAX_QUOTES_PER_AUTHOR` | limits what one key can add |
| Quotes in a thread | the 1,000 oldest | `MAX_QUOTES` | with false dates, 32 keys can fill it |
| Ballots in a box | 1,000, of the members who joined first | `MAX_BALLOTS` | decided by the user |
| Votes on a ballot, or members on one in the reputation box | 100 | `MAX_LINES` | decided by the user |
| Notes on the front page, and on each tag page | the 2,000 newest, and the first posts of their threads | `MAX_NOTES` | up to 4,000 in all, which take 1.3 s to check, and 3.0 s when every author is another (measured on this computer). Freenet stops a contract after 5 s, so a slow computer may refuse such a page |
| Of these by one member | 200 | `MAX_NOTES_PER_MEMBER` | ten keys can fill the page |
| Notes in the box of a member | the 1,000 newest threads, and the 1,000 newest replies | `MAX_NOTES` | decided by the user; a full one has 1.6 MB and takes 0.9 s to check (measured on this computer) |
| Summary of a box | 256 groups of 16 bytes | `MAX_GROUPS`, `GROUP` | a new note on a full page sends only a few KB |

**In the names.** A change renames everyone, so it is only possible before the trial.

| What | Number | Name | Why |
| --- | --- | --- | --- |
| Slow hash | 1 MiB, two passes | `MEMORY_KIB`, `PASSES` | 1 to 2 ms for each name in a browser |
| Characters after the word | 6 | | decided by the user |

**In the clients.** These can change at any time. A contract does not check them.

| What | Number | Name | Why |
| --- | --- | --- | --- |
| Attached file | 4 MiB | `MAX_FILE` | decided by the user |
| Preview | 100 KiB | `MAX_PREVIEW` | it loads without a click; ours have 5 to 20 KB |
| Side of a preview | 800 dots | `MAX_PREVIEW_SIDE` | 38 bytes can unfold into gigabytes |
| Preview that we make | 400 by 300 dots, quality 0.8 | `SIZE` | twice what a page shows, for screens with small dots |
| Picture for the preview of a video | at 1 second, or in the middle of a shorter video | | decided by the user |
| Wait for one answer from Freenet | 120 s | `PATIENCE` | |
| Wait before connecting again | 2 s | | |
| Dates ahead of our clock | 1 hour | | a later date counts as the oldest |
| Threads on a page, and replies of a member | 40 | `THREADS_ON_A_PAGE` | |
| Replies under a thread | 2 | `NEWEST` | decided by the user |
| More members who like than dislike the voter's posts, for a vote that weighs 2, and 3 | 5, and 20 | `STEPS` | decided by the user |
| Weight against a post, more than for it, that folds it | 5 | `FOLD` | decided by the user; no member can do it alone |
| Reading the reputation box again | after 10 minutes | `WEIGHTS_STAY` | a full one has 4.5 MB |
| Trying the reputation box again after a vote | 5 times, 5 s apart | `TRIES` | |
| Asking again who is logged in, when no answer came | after 3 s | in `Session::look` | |
| First letters of a folded post | 20 | | as sofiechan |
| Countdown before a page loads a new version | 15 s | `COUNTDOWN` | as River |
| The same for a page in the background | 30 to 120 s | `HIDDEN`, `SPREAD` | as River; not all at once |
| Lines before a post is folded | 40 | `LINES` | |
| Rest of the mouse before a list shows a post | 0.5 s | `REST` | decided by the user; `>>` links do not wait |
| Files to load at the same time, to keep them | 8 | `AT_ONCE` | |
| Wait for these at first | 10 s | `FIRST` | a post can name files that do not exist, and Freenet looks a minute for each; they come last |
| Largest box of a file that is kept | 4 MiB and 64 KiB | `MAX_BOX` | more than any allowed file takes |
| Trying again to keep a thread | 3 times, 10 s apart | `TRIES` | after that, the next visit does it |
| Before a page says that Freenet is still looking for a thread | 5 s | in `Searching` | |
| Characters of a post's ID | 8 shown, 16 in links and in `>>` of the reply button | | a post whose ID starts with the same 8 can be made in under an hour |

## Keeping the board

**A thread lives as long as somebody keeps it.** A node that is merely switched on does not help, because it holds what nobody subscribes to
only while it has room: of 14 nodes on a private network with few connections, seven had none of ten new threads (tested). No server has to
keep one: the button "Keep" in a thread makes the reader's own node keep it, with its pictures, videos and previews, also when the browser
is closed. The same button keeps the posts of a member. It needs no SkeletonKey. Nobody keeps a thread without a click, not even one that they started. Everyone keeps the front page,
the tag pages, the reputation box and the webUI by themselves.

- **`freechan-delegate` does one thing.** It subscribes to the box in its settings, and holds a note for the page that
  set it up. No other page can read or change that. A note is replaced only by whoever knows the one that is there, so
  a tab notices when another one has kept or let go of the same thread, and steps back. Each box has a delegate of its own, and all share one program. **It must never
  change after its release**: another built file is another delegate, which knows nothing of what the old one keeps.
- **`client/src/keep.rs` does the rest**, for every client. Opening a kept thread brings its keeping up to date: it adds new files,
  lets go of those of hidden posts and banned members, asks again for whatever the node has lost, and after a move keeps the
  new box, and lets go of the old one when the new one has everything. What was interrupted, also letting go, or is not found, follows at the next visit.
- **A file is kept only if the webUI would show it.** A post can name any box, so the client checks that this one belongs to
  our file contract, is not larger than our largest file needs, and holds what the post says. The note remembers the claims that
  were false, so those files load only once. A file that did not come within 10 s is noted too, and from then on it is looked for after all others.
- **Letting go works only in part today.** Freenet 1.0.0 lets no web page remove a delegate, and refuses the request of a delegate
  to unsubscribe (<https://github.com/freenet/freenet-core/issues/5600>). So after "Kept" is clicked again, the node
  adds nothing new and forgets that it was meant to keep the thread, but it holds what it has until it has no room, and
  then treats it like what is still kept. The same goes for the pictures of hidden posts, and for the old boxes after a move. The
  delegate asks to unsubscribe all the same, so this works as soon as Freenet allows it, for whatever is let go of from then
  on. What was let go of before stays, unless the thread is kept and let go of once more. A program outside the browser can
  let go of what it keeps itself.
- **Others can find out what somebody keeps**, and that can weaken a mask. The button says so. Other nodes may see which boxes a node
  subscribes to. And any other Freenet app that the same person opens can ask the node whether there is a delegate for a
  thread that the app already knows of, because the node answers differently when there is none. Or it asks for the thread and measures the time: a node
  that subscribes to a box answers from its own disk. That works against every Freenet app, and only Freenet can
  repair it, so we do not hide the delegates either (all read in the source).
- **A node remembers at most 4,096 subscriptions of delegates**, for all apps together (read in the source). That is about four full threads
  with a picture in each post. More than that work too, but only until the node restarts, and then the next visit to the thread
  repairs it. At the limit, a new one takes the place of one of the delegate that has the most, which can belong to another app, or is
  not remembered if none has more than one.
- **A node renews only about 2,000 subscriptions in time** (read in the source of Freenet 1.0.0). With more, news may come late. That this
  also counts for those of delegates is assumed.
- The user can give Freenet more room than 5 GB: `max-hosting-disk` in its `config.toml`, in bytes. It still takes at most half of the disk space
  that is free or already its own, unless `hosting-disk-pct = 0.5` is raised too (read in the source).

Measured on a private network with Freenet 1.0.0, by a program outside the browser: a thread with 500 pictures of 100 KB and
their previews, in 1,001 boxes, was kept in 67 s. A second visit, which checks them all, took 1.8 s. After a restart the node had all boxes, and
came back to 663 of the 1,001 subscriptions within two minutes. Letting go of all took 8 s.

## Old threads

The front page and the tag pages hold only the newest notes, so an old thread falls off them. It
still exists as long as some node keeps it, and its link still works, but no page leads to it.

A thread of a banned member stays on these pages only as long as somebody else, who is not banned,
has a reply there.

`freechan-admin ban` can miss such a thread: it knows only those that are on the lists, or were during an
earlier ban. When somebody opens such a thread, the webUI leaves out the replies of the banned member all
the same, and brings the ban there (tested).

## The page of a member

A click on a name opens it: the threads that the member started, and behind a link their replies. The link names their key,
because nothing leads from a name back to it.

- **The box of the member remembers what the front page forgets.** Sending a post does not touch it. Whoever
  opens the page brings it what the front page still has of the member, with the bans, and the records of posts there that were hidden.
  The webUI does the same once when it opens, for the member who is logged in. If that fails, the next visit does it. The
  notes are signed, so nobody can bring a false one. Whoever makes a new box brings it nothing more until the next visit.
- So a post that leaves the front page before anybody has done this is missing. So is one that somebody
  kept off the front page with a changed client.
- The page shows what the front page has at once, because Freenet looks long for a box that nobody has made yet. It follows the front page, where new posts
  arrive first.
- A note does not hold the title of its thread. The webUI reads each thread on the page for its votes, and the title comes along.
- An entry can lead to a thread that nobody keeps any more. "Keep" on this page keeps the box, not the threads in it. A
  box that nobody keeps can vanish, and then only what is still on the front page comes back.
- `client/src/profile.rs` does the work for every client.

Measured with a full box: a logged-in member's page has about 0.1 s more to do when it opens, on top of 0.85 s. With the
processor slowed down 4 times, 0.6 s on top of 3.6 s. That includes the login itself.

## Sending a post

`client/src/send.rs` does this, for every client:

1. The preview and the file, if there are any, each in its own box, at the same time.
2. Read the front page, for the tags and the bans of the board. The bans go along to every box below.
3. The post, to its thread. For a reply, look first whether the thread is there. For a new
   thread, make the box at once.
4. **Read the thread again.** A box does not say that it left a post out, and a refused post
   must not leave notes that lead nowhere. What is in the thread shows why: the member is banned
   or has too many replies, or the thread is closed or full.
5. Then its note to the front page, to the page of each tag that the admin made, and to each
   other thread that it quotes. In lists, **send a reply together with the note of its thread,
   in one delivery**: a small copy of the box that holds both. Sent one after the other, both
   are lost if the thread is too old to be listed.

Any other box is changed first, and only made if that fails, because then nobody has it yet. Freenet looks for
a box that it does not have for some seconds before it says no, so a box that is certainly new is made without asking. Send one
change at a time on each connection: an error does not say which change it is about.

Freenet cannot change several boxes as one step. When something fails, the same signed post is
sent again to all of them. That is safe, because sending the same record twice changes nothing.

## New posts appear by themselves

The webUI follows the box of the page that is open, and stops when the reader leaves it. So apart from what it keeps, the node
keeps no more up to date than somebody looks at. Each change brings the whole box again. "Live: on" in the header turns this off and
on. The tab forgets the choice when it closes or loads a new version, because Freenet lets a page keep nothing.

## Moving to new contracts

When a contract changes, its boxes get new addresses and start empty. The settings of the board
(`board.json`) name the contracts it uses now and all `earlier` ones. The webUI contains these settings,
so publishing a new webUI is the whole move. Nobody copies the board: whoever opens a page carries it, as in
River. `client/src/moved.rs` does it for every client:

- A page is read from its new box and from each older one. They are put together with the rules of the new
  contract. What the new box lacks is shown at once, and sent to it. So a reply that somebody still wrote to the
  old box comes along too, whenever that is.
- No key is needed for this, because the new contract checks every signature. A post that the new rules
  refuse is left out and does not hold up the others. It stays in the old box, where no page shows it.
- A new field in a box needs `#[serde(default)]`, or the new contract cannot read the old boxes.
- The bans of the front page go along. Nothing is sent before the new front page is there and has them, or the posts of somebody who was
  banned after the move would come back.
- A thread that nobody opens stays in its old box, as long as somebody keeps it there.
- A program that needs one box, such as when a post is sent, looks at the older ones only when the new one
  is not there. Before a ban, `freechan-admin` reads them all, to show what the ban deletes.
- A board from before members had boxes needs a move to get them, which leaves all other boxes where they are.
- A board from before voting has no older reputation box, so that one starts empty. `board.json` does not name one for
  its earlier contracts.
- Links stay the same: they name the thread and the post, not a box.

A page that was opened before the move still writes to the old boxes. `webui/src/version.rs` follows the box of the
webUI itself. When that changes, it waits until the node serves another build, and offers to load it. As in River,
a page that is seen counts down first, and one in the background loads by itself. The login stays. While something could be lost, the
page only says that there is a new version: something is written or on its way, "Keep" is at work, or a window is open.

Each build of the webUI is in a folder that is named after its contents. Freenet tells browsers nothing about how
long they may keep a file, and they could mix an old program with a new page for days (read in the source, and seen
in the headers that a node sends).

Tested on a private network with contracts that differ but have the same rules: up to seven moves of a board
of 90 threads. The first visitor's browser needs a quarter of a second for each older front page. Also one move of 30 threads
to rules that really differ: a new field, and 2 replies for each member in a thread. What was too much was left out,
all else came along, and later visits sent nothing. And one move from the contracts without ballots to those of today:
the threads that were opened came along, votes on them reached the other node, and a ban removed the member's votes from both boxes.

## Attachments

A post can have one file: an AVIF image, still or moving, or a WebM video with AV1 and Opus.

- **The contract** is the one that freenet-git (<https://github.com/freenet/freenet-git>, version
  0.1.28, LGPL-3.0) made for its packs, unchanged. We keep our own copy, because another version
  would change the addresses. It checks only that the contents fit the hash in its settings, so a
  file can never change, and anyone may put any file in one.
- **The link.** The file is packed in the way of a Freenet website, so the node also serves it
  alone, at `/v1/contract/web/<address>/image.avif`. Written without a node, that is
  `freenet:<address>/image.avif`. The name is always `image.avif` or `video.webm`, and says
  nothing about freechan or the member.
- **In the post** are the address, name and hash of the file, and of a preview.
- **The preview** is a small WebP picture that does not move, about 400 by 300 dots, in a box of
  its own. The sender's browser makes it: of a video, at one second. WebP, because no browser that
  we tried can make AVIF.
- **A client checks everything itself**, since the contract cannot: the hash, the size, and the
  kind, worked out from the bytes. Of a preview it also checks the sides before showing it, because
  38 bytes can unfold into gigabytes. It loads the preview at once, and the file only when the
  reader looks at it. Without a good preview, or when the file is not what the post says, it shows
  the link, and loads nothing. Someone can still post a preview that lies about its file. The admin
  can hide such a post.
- Hidden data in a file, such as the place in a photo, stays in it. Members see to that
  themselves.

A post names its file by address and is signed, so the contract for files must never change.

## Why it is built this way

- **One box for each thread.** Small boxes are quick to open and to check, and one bad thread
  cannot harm the others.
- **As little as possible in the contracts.** Changing a contract moves the board to new
  addresses. What may change often, such as how a score is worked out, belongs in the code
  that clients share.
- **Boxes do not depend on each other.** No contract reads another box, so each kind can
  change without moving the others.

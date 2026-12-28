# How freechan works

What the contracts do today, and why. Read in the source on 27 December 2026, unless it
says otherwise. Whoever changes the code changes this document in the same branch. What
we plan to change is in `HANDOFF.md`.

## Boxes

Everything on a board is kept in contracts. Picture a contract as a box with two
compartments: the rules, which are a program, and the contents. A box also has settings,
fixed when it is made. Its address is a hash of the rules and the settings, so a change to
either gives a new box.

| Box | One for each | Contents |
| --- | --- | --- |
| `freechan-thread-shard` | thread | first post, replies, votes on them, notes of posts elsewhere that quote them, bans, hidden posts, whether it is closed |
| `freechan-index` | board, tag, and month of the archive | a note of each post, in the archive of each first post and a few replies; bans, and hidden posts; on the front page also the tags of the board |
| `freechan-user-shard` | member | notes of their own posts, votes about them, bans, and hidden posts |
| `freechan-page` | board | the webUI, with a version; the highest wins |
| `client/file-contract.wasm`, not ours | file, and preview | the file |

The front page, the tag pages and the archive share one program. A setting tells them apart.

Any computer on Freenet may hold a copy of a box. The rules run on each of them and refuse
what is not allowed. A client can lie, so a check that only a client makes protects nobody.

## Keys

`docs/keys.md` says who has which key, how the signatures and certificates of OpenSSH work, and why.
In the code:

- `common/src/ssh.rs` rebuilds what OpenSSH signs, and checks it. `common/src/lib.rs` checks the whole
  chain: the admin approved the issuer, the issuer admitted the member, the member signed the post.
- The settings of every box name the **admin key**, and those of the webUI's box the **page key**. The
  files need no key. Each post and vote carries the approval of its **issuer** and the certificate of its
  author, so a box can check it by itself, every time.
- A signature is made for one purpose (its namespace) and for one board. Used for another, it is false.
- `freechan-admin` never sees the keys of the board. It asks one agent for each (`tools/src/agent.rs`), and
  checks what comes back. `docs/launch.md` says how to use it.

The webUI has a contract of our own, because the one that comes with Freenet wants a signature over the
whole webUI, and an agent takes at most 256 KB (tested). Ours has the signature over a hash. It keeps
Freenet's format for websites, so a node serves it in the same way. **It must never change after the
launch**, or everyone needs a new address.

A **SkeletonKey** is the member key with its certificate, as a text that `ssh-keygen` reads too.
"Export ID" gives it, and "Import ID" takes it. The webUI keeps it in the memory of the tab and nowhere
else.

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
can make a false one. The front page, tag pages, archive and profiles hold notes. A thread holds the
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
2. **Add** the records. Where two are about the same thing, the newer one wins. Between two
   equally new votes the approving one wins, and between other records the one with the
   smaller bytes.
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
  them. `freechan-admin` delivers it to the lists, to every thread that it knows of, and to the profile of
  the member; in a thread that starts later, the member can still write. Their votes in the profiles of
  others stay until a client brings the ban there.
- An issuer can be banned like a member, after its key was stolen. The ban names the members to keep, and
  everyone else whom that issuer admitted is out. The newest such ban counts, so the list can be corrected.
  `freechan-admin` always sends the newest that it knows, because what an older one deletes does not come
  back. It sends such a ban to no profile.
  A client brings the bans of the front page to every box that it writes to, because a new box knows of none.
- Closing a thread names the replies that stay. Votes go on.
- A full thread keeps the replies with the oldest dates. With false dates, someone can push
  out newer replies for good. The limit for each member keeps that to 100 a key.
- A full front page keeps the notes with the newest dates, and the first posts of their
  threads. No contract can tell a date in the future, because it may not read the clock. A
  client counts such a date as the oldest. But ten keys with such dates can fill the page and
  push out everything else, until they are banned. The threads themselves are not harmed.
- Hiding a post adds a signed record. In its thread the post stays, and clients do not show
  it. Everywhere else its note goes.
- For votes, the newest from each member about each target counts.
- Votes and quotes stay only while the post that they are about is there, and the note of a
  reply only while the note of its thread is.
- The admin signs all tags of the board as one list, and the newest list counts. Anyone can
  write another tag in a post. Clients do not show it.

A sender is not told when a record is left out. A client must read the thread again to see
whether its post is there.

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
| Quotes by one member in a thread | 32 | `MAX_QUOTES_PER_AUTHOR` | no limit for all members together: about 15,000 would reach the 5 s (calculated), so 480 keys. Open, as for votes |
| Votes in a thread | no limit | | open, see session 11 in `HANDOFF.md` |
| Notes on the front page, and on each tag page | the 2,000 newest, and the first posts of their threads | `MAX_NOTES` | up to 4,000 in all, which take 1.3 s to check, and 3.0 s when every author is another (measured on this computer). Freenet stops a contract after 5 s, so a slow computer may refuse such a page |
| Of these by one member | 200 | `MAX_NOTES_PER_MEMBER` | ten keys can fill the page |
| Threads in a month of the archive | the 1,000 newest | `THREADS_IN_ARCHIVE` | with their replies, 4,000 notes again |
| Of these by one member | 100 | `THREADS_IN_ARCHIVE_PER_MEMBER` | ten keys can fill the month |
| Replies to each thread in the archive | 3 | `REPLIES_IN_ARCHIVE` | one would do, but its author can be banned too |
| Notes in a profile | 500 threads and 500 replies | `MAX_NOTES` | |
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
| Threads on a page | 40 | `THREADS_ON_A_PAGE` | |
| Newest replies under a thread | 2 | `NEWEST` | decided by the user, until voting works |
| Countdown before a page loads a new version | 15 s | `COUNTDOWN` | as River |
| The same for a page in the background | 30 to 120 s | `HIDDEN`, `SPREAD` | as River; not all at once |
| Lines before a post is folded | 40 | `LINES` | |
| Characters of a post's ID | 8 shown, 16 in links and in `>>` of the reply button | | a post whose ID starts with the same 8 can be made in under an hour |

**In `freechan-annals`.** These can change at any time.

| What | Number | Name | Why |
| --- | --- | --- | --- |
| Questions open at the same time | 16 in each of three lines: likely there, perhaps missing, files | `PLACES` | Freenet searches 60 s for a missing box, and that must not hold up the others |
| Boxes for each connection | 400 | `BOXES_PER_CONNECTION` | Freenet allows 500 |
| Asking again for lists, threads and profiles that were not there | every 5 minutes | `RETRY` | the node may have had no connection yet |
| Asking again for everything | each hour | `RETRIES_IN_A_ROUND` | a busy node drops news |
| Starting from nothing | each day | `LIFE` | forgets the files of banned members and of hidden posts |
| Largest box of a file | 4 MiB and 64 KiB | `MAX_BOX` | more than any allowed file takes |
| Wait for one answer | 120 s | `PATIENCE` | |

## Keeping the board

A Freenet node keeps a box up to date only while somebody follows it through that node. It keeps
one that nobody follows only while it has room to spare, and gives up followed ones last. So a
thread that nobody reads can vanish when its members switch off their computers, and a node that is
merely switched on does not help: of 14 nodes on a private network with few connections, seven had
none of ten new threads (tested).

`tools/src/bin/freechan-annals.rs` runs beside an always-on node and follows every box of the board:
the lists, and from them each thread, profile and attached file. In the same test, its node had all
ten, with their replies and files. It needs no keys and only the settings of the board, so it is no
central server: anyone can run one, and the board goes on without it.
`tools/freechan-annals.service` starts it on Linux.

- After a move it follows the older boxes too, because they hold what nobody has opened since.
- It does not follow the files of hidden posts and banned members. Those that it followed before,
  it forgets within a day. Freenet then throws them away when it needs the room, not at once.
- A member can attach the address of anything on Freenet. `freechan-annals` lets go of what is
  larger than a file may be, but it does not limit their number. So watch the number of files in its
  log, and ban who floods it.
- One node keeps about 2,000 followed boxes up to date (read in the source of Freenet 1.0.0). More
  than that still stay on the node, but news may come late.
- Freenet gives all boxes together 5 GB at most, and at most half of the disk. A node for a large
  board needs `--max-hosting-disk`.

## The archive

The front page and the tag pages hold only the newest notes, so an old thread falls off them,
though it still exists. The archive keeps it findable: each month, in UTC, has a box with the
first posts that carry a date in that month. A client knows the months from the
day when the board began, which is in `board.json`.

A thread of a banned member stays only if somebody else, who is not banned, has replied in it. So
good threads survive their author, and unanswered spam does not. The box cannot see the thread, so
it also holds up to three replies of each, by three other members, the oldest first. A thread
without replies from others could not stay either way: nobody can tell whether a banned member
wrote it before or after the ban.

## Sending a post

`client/src/send.rs` does this, for every client:

1. The preview and the file, if there are any, each in its own box.
2. Read the front page, for the tags and the bans of the board. The bans go along to every box below.
3. The post, to its thread. For a reply, look first whether the thread is there. For a new
   thread, make the box.
4. **Read the thread again.** A box does not say that it left a post out, and a refused post
   must not leave notes that lead nowhere. What is in the thread shows why: the member is banned
   or has too many replies, or the thread is closed or full.
5. Then its note to the front page, to the page of each tag that the admin made, to the month of
   the archive in which the thread began, to the author's profile, and to each other thread that it
   quotes. In lists, **send a reply together with the note of its thread, in one delivery**: a
   small copy of the box that holds both. Sent one after the other, both are lost if the thread is
   too old to be listed.

A box is changed first, and only made if that fails, because then nobody has it yet. Send one
change at a time: an error does not say which change it is about.

Freenet cannot change several boxes as one step. When something fails, the same signed post is
sent again to all of them. That is safe, because sending the same record twice changes nothing.

## New posts appear by themselves

The webUI follows the box of the page that is open, and stops when the reader leaves it, so the node keeps no more up
to date than somebody looks at. Each change brings the whole box again. "Live: on" in the header turns this off and
on. The tab forgets the choice when it closes, because Freenet lets a page keep nothing.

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
- A thread that nobody opens stays in its old box. `freechan-annals` follows the old boxes too, so it is not lost.
  A profile moves when its member logs in.
- A program that needs one box, such as when a post is sent, looks at the older ones only when the new one
  is not there. Before a ban, `freechan-admin` reads them all, to show what the ban deletes.
- Links stay the same: they name the thread and the post, not a box.

A page that was opened before the move still writes to the old boxes. `webui/src/version.rs` follows the box of the
webUI itself. When that changes, it waits until the node serves another build, and offers to load it. As in River,
a page that is seen counts down first, and one in the background loads by itself. A member's page only says so,
because loading it again logs them out.

Each build of the webUI is in a folder that is named after its contents. Freenet tells browsers nothing about how
long they may keep a file, and they could mix an old program with a new page for days (read in the source, and seen
in the headers that a node sends).

Tested on a private network with contracts that differ but have the same rules: up to seven moves of a board
of 90 threads. The first visitor's browser needs a quarter of a second for each older front page. Also one move of 30 threads
to rules that really differ: a new field, and 2 replies for each member in a thread. What was too much was left out,
all else came along, and later visits sent nothing.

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

# How freechan works

What the contracts do today, and why. Read in the source on 26 December 2026, unless it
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
| `client/file-contract.wasm`, not ours | file, and preview | the file |

The front page, the tag pages and the archive share one program. A setting tells them apart.

Any computer on Freenet may hold a copy of a box. The rules run on each of them and refuse
what is not allowed. A client can lie, so a check that only a client makes protects nobody.

## Keys

All signatures are Ed25519.

1. The **admin key** signs a certificate for the **issuer key**. The admin's public key and
   this certificate are in the settings of every box except the files.
2. The issuer key signs each member's public key. That is their **credential**.
3. The **member key** signs posts and votes. Each carries the credential, so every box can
   check the whole chain by itself, every time.

The admin key also signs tags, bans, hidden posts and closed threads. Because the
certificate is in the settings, replacing the issuer key gives every box a new address.

A **SkeletonKey** is the member key with its credential, as a text. "Export ID" gives it, and
"Import ID" takes it. The webUI keeps it in the memory of the tab and nowhere else.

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
`some_name (qaanguuthroth.c1597a)`. The credential also says since when the member has the key.

## Posts and notes

A **note** is a signed post without its text. The author does not sign the text itself, but a
hash of it, together with its first 200 bytes and everything else: the chosen name, thread,
date, title, tags, attachment, and the posts that it quotes. So the signature also proves the note, and nobody
can make a false one. The front page, tag pages, archive and profiles hold notes. A thread holds the
notes of posts elsewhere that quote its own.

A post's ID is the BLAKE3 hash of the bytes its author signed. In a reply, these include the
ID of its thread, so nobody can copy an honest reply into another thread. A box works out the
ID of each post and does not take it from the sender. A thread's ID is the ID of its first
post, and is in the settings of its box, so the first post can never be replaced.

A note proves that a member wrote the post, not that the thread still has it.

## Merging

Copies of a box change separately and then merge. Once two copies have met, they must hold
the same, and meeting again must change nothing. The way to get there is to decide
everything by fixed rules that look only at the records, never at which came first.

Every box but the files takes every change in three steps, whether it is a single record, a
whole copy or a new box. `common/src/v2/contents.rs` holds the steps, and each contract its own
rules:

1. **Check** each record by itself: its signature, its credential, and that it is filed in
   its own place. One forged record refuses the whole delivery.
2. **Add** the records. Where two are about the same thing, the newer one wins. Between two
   equally new votes the approving one wins, and between other records the one with the
   smaller bytes.
3. **Settle**: leave out what the bans, the closing and the limits do not allow. This
   refuses nothing, so an unwanted record never keeps the others out.

To find out where two copies differ, one sends a summary: its records in up to 256 groups, and
a hash of each group. The other sends its records of the groups that differ. So one new note
on a full front page of 1.7 MB costs only a few KB.

What is left out is gone, unless some copy still has it. For example, a reply that found the
thread full does not come back when a ban makes room.

The date of a post comes from its author, who can lie. So nothing may depend on whether a
post was written before or after a ban or a closing:

- A ban is permanent, and removes everything that the member did, except the first posts of
  their threads, because the threads hang on them. The front page and the tag pages list such a
  thread only while others have replies in it. A ban names no box, so the same record is valid
  in all of them. Today someone has to deliver it to each box.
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

## Limits

| What | Limit |
| --- | --- |
| Text of a post | 16 KiB |
| Posts in a thread | 500, the first included |
| Replies by one member in a thread | 100 |
| Quotes by one member in a thread | 32 |
| Title | 256 bytes |
| Tags | 1 to 8, of up to 32 bytes: `a` to `z`, digits and `-`. Only a first post has any |
| Posts that one post quotes | 10 |
| Chosen name | 24 characters |
| Attached file | 4 MiB. Only clients check this |
| Preview | 100 KiB, and 800 dots on a side. Only clients check this |
| Front page, and each tag page | the 2,000 newest notes, at most 200 of them by one member, and the first posts of their threads |
| Month of the archive | the 1,000 newest threads, at most 100 of them by one member, with 3 replies each |
| Notes in a profile | 500 threads and 500 replies |

## The archive

The front page and the tag pages hold only the newest notes, so an old thread falls off them,
though it still exists. The archive keeps it findable: each month, in UTC, has a box with the
first posts that carry a date in that month. A client knows the months from the date of the
issuer's certificate.

A thread of a banned member stays only if somebody else, who is not banned, has replied in it. So
good threads survive their author, and unanswered spam does not. The box cannot see the thread, so
it also holds up to three replies of each, by three other members, the oldest first. A thread
without replies from others could not stay either way: nobody can tell whether a banned member
wrote it before or after the ban.

## Sending a post

`client/src/send.rs` does this, for every client:

1. The preview and the file, if there are any, each in its own box.
2. The post, to its thread. For a reply, look first whether the thread is there. For a new
   thread, make the box.
3. **Read the thread again.** A box does not say that it left a post out, and a refused post
   must not leave notes that lead nowhere. What is in the thread shows why: the member is banned
   or has too many replies, or the thread is closed or full.
4. Then its note to the front page, to the page of each tag that the admin made, to the month of
   the archive in which the thread began, to the author's profile, and to each other thread that it
   quotes. In lists, **send a reply together with the note of its thread, in one delivery**: a
   small copy of the box that holds both. Sent one after the other, both are lost if the thread is
   too old to be listed.

A box is changed first, and only made if that fails, because then nobody has it yet. Send one
change at a time: an error does not say which change it is about.

Freenet cannot change several boxes as one step. When something fails, the same signed post is
sent again to all of them. That is safe, because sending the same record twice changes nothing.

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
  kind, worked out from the bytes. Of a preview it also checks the sides before showing it,
  because 38 bytes can unfold into gigabytes. It loads the preview at once, and the file only when the
  reader looks at it. Without a good preview, or when the file is not what the post says, it shows
  the link, and loads nothing. Someone can still post a preview that lies about its file. The
  admin can hide such a post.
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

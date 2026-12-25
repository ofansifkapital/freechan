# How freechan works

What the contracts do today, and why. Read in the source on 25 December 2026, unless it
says otherwise. Whoever changes the code changes this document in the same branch. What
we plan to change is in `HANDOFF.md`.

## Boxes

Everything on a board is kept in contracts. Picture a contract as a box with two
compartments: the rules, which are a program, and the contents. A box also has settings,
fixed when it is made. Its address is a hash of the rules and the settings, so a change to
either gives a new box.

| Box | One for each | Contents |
| --- | --- | --- |
| `freechan-thread-shard` | thread | first post, replies, votes on them, quotes from other threads, bans, hidden posts, whether it is closed |
| `freechan-index` | board, and tag | the list of threads, with a short note for each post, and hidden posts; on the front page also the tags and bans |
| `freechan-user-shard` | member | notes of their own posts, votes about them, and hidden posts |
| `freechan-media-contract` | image | the image |

The front page and the tag pages share one program. A setting tells them apart.

Any computer on Freenet may hold a copy of a box. The rules run on each of them and refuse
what is not allowed. A client can lie, so a check that only a client makes protects nobody.

## Keys

All signatures are Ed25519.

1. The **admin key** signs a certificate for the **issuer key**. The admin's public key and
   this certificate are in the settings of every box except the image.
2. The issuer key signs each member's public key. That is their **credential**.
3. The **member key** signs posts and votes. Each carries the credential, so a thread can
   check the whole chain by itself, every time.

Quotes carry the credential too. Notes do not yet.

The admin key also signs tags, bans, hidden posts and closed threads. Because the
certificate is in the settings, replacing the issuer key gives every box a new address.

A **SkeletonKey** is the member key with its credential, as a text. "Export ID" gives it, and
"Import ID" takes it. The webUI keeps it in the memory of the tab and nowhere else.

## Names

A member's name is worked out from their public key, so no box holds it: a word, then four
characters, as in `skazothoth-d4a9`. There are several million words, some more common than
others, so two members can get the same one, and the four characters tell them apart.

Both come out of a slow hash (Argon2id, 1 MiB, two passes; 1 to 2 ms in a browser). To find
a key with a given word, one processor needs from a quarter of an hour to several hours. For
the four characters too, it needs from one or two years to several decades. **Any change to
`client/src/name.rs` renames everyone.**

## IDs

A post's ID is the BLAKE3 hash of the bytes its author signed. In a reply, these include the
ID of its thread, so nobody can copy an honest reply into another thread. A thread works out
the ID of each new post and does not take it from the sender. Notes name a post by its ID,
and nothing checks that such a post exists. A thread's ID is the ID of its first post, and is in
the settings of its box, so the first post can never be replaced.

## Merging

Copies of a box change separately and then merge. Once two copies have met, they must hold
the same, and meeting again must change nothing. The way to get there is to decide
everything by fixed rules that look only at the records, never at which came first.

A thread takes every change in three steps, whether it is a single record, a whole copy or a
new box:

1. **Check** each record by itself: its signature, its credential, and that it is filed in
   its own place. One forged record refuses the whole delivery.
2. **Add** the records. Where two are about the same thing, the newer one wins, or for
   quotes the older one. Between two equally new votes the approving one wins, and between
   other records the one with the smaller bytes.
   This must agree with step 3: when a limit keeps the oldest, the oldest must win here
   too, or three copies can go round in a circle.
3. **Settle**: leave out what the bans, the closing and the limits do not allow. This
   refuses nothing, so an unwanted record never keeps the others out.

What is left out is gone, unless some copy still has it. For example, a reply that found the
thread full does not come back when a ban makes room.

The date of a post comes from its author, who can lie. So nothing may depend on whether a
post was written before or after a ban or a closing:

- A ban is permanent, and removes everything that the member did in the thread, except a
  first post, because the thread hangs on it. A ban names no thread, so the same record is
  valid in all of them. Today someone has to deliver it to each thread.
- Closing a thread names the replies that stay. Votes go on.
- A full thread keeps the replies with the oldest dates. With false dates, someone can push
  out newer replies for good. The limit for each member keeps that to 100 a key.
- Hiding a post adds a signed record. The post stays, and clients do not show it.
- For votes, the newest from each member about each target counts.
- Votes and quotes stay only while the post that they are about is there.

A sender is not told when a record is left out. A client must read the thread again to see
whether its post is there.

The other contracts do not work this way yet; `HANDOFF.md` lists where they fail. Tags can
even be removed.

## Limits

| What | Limit |
| --- | --- |
| Text of a post | 16 KiB |
| Posts in a thread | 500, the first included |
| Replies by one member in a thread | 100 |
| Quotes by one member in a thread | 32 |
| A tag | 32 bytes |
| Image | 4 MiB |
| Threads shown on the front page | 500 |
| Threads on a board | 10,000 |
| Threads on a tag page | 500, with 20 notes each |
| Notes in a profile | 500 threads and 2,000 replies |

## Sending a post

1. The image, if there is one, in its own box.
2. The post, to its thread. For a new thread, first make the box.
3. **Read the thread again, and wait until the post is there.** Otherwise a refused post leaves notes that lead
   nowhere, and nobody can remove them.
4. Make the boxes of the author's profile and of the tag pages, if they do not exist yet.
5. Then a note to the front page, to the author's profile and to each tag page. A new
   thread is registered on the front page and tag pages before its note. Each quoted post
   in another thread gets a record there.

Freenet cannot change several boxes as one step. A client keeps what it has not sent yet
and tries again. That is safe, because sending the same record twice changes nothing.

## Images

An image box holds one packed file, `image.avif`. The contract checks its size and hash,
and does not look inside. The post holds a second hash, of the image itself. **A client
must check it before showing the image.** A post names its image by address and is signed,
so the image contract must never change.

## Why it is built this way

- **One box for each thread.** When two copies differ, the whole contents are sent. Small
  boxes keep that cheap, and one bad thread cannot harm the others.
- **As little as possible in the contracts.** Changing a contract moves the board to new
  addresses. What may change often, such as how a score is worked out, belongs in the code
  that clients share.
- **Boxes do not depend on each other.** No contract reads another box, so each kind can
  change without moving the others.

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
| `freechan-name-registry` | board | the names that members claimed |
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

The admin key also signs tags, bans, hidden posts, closed threads and the removal of
names. Because the certificate is in the settings, replacing the issuer key gives every
box a new address.

## IDs

A post's ID is the BLAKE3 hash of the bytes its author signed. A thread works it out for
each new post and does not take it from the sender. Notes name a post by its ID, and
nothing checks that such a post exists. A thread's ID is the ID of its first post, and is in
the settings of its box, so the first post can never be replaced.

## Merging

Copies of a box change separately and then merge. Merging must give the same contents in
any order, and doing it twice must change nothing. The way to get there is to only add
records, and where two exclude each other, to pick one by a fixed rule.

The contracts do not keep to this everywhere yet; `HANDOFF.md`, sessions 4 to 7, lists
where they fail. Tags and names can even be removed.

- Hiding a post adds a signed record. The post stays, and clients do not show it.
- A ban is permanent. If it could be lifted, an old copy would bring it back.
- For votes, the newest from each member about each target counts.

## Limits

| What | Limit |
| --- | --- |
| Text of a post | 16 KiB |
| Posts in a thread | 500, the first included |
| Image | 4 MiB |
| Threads shown on the front page | 500 |
| Threads on a board | 10,000 |
| Threads on a tag page | 500, with 20 notes each |
| Notes in a profile | 500 threads and 2,000 replies |

## Sending a post

1. The image, if there is one, in its own box.
2. The post, to its thread. For a new thread, first make the box.
3. **Wait until the thread accepts it.** Otherwise a refused post leaves notes that lead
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
- **Boxes hardly depend on each other.** Only threads and profiles read another box, the
  names, and we want to end that.

# Keys, signatures and certificates

Decided and built on 27 December 2026. `docs/design.md`, "Keys", says where it is in the code.

The principle: use what OpenSSH has, and add nothing of our own that we would have to maintain. All
commands here were tried with OpenSSH 10.0 and throwaway keys.

## Who has which key

All are ordinary Ed25519 SSH keys, made with `ssh-keygen`.

| Key | Who has it | What it signs |
| --- | --- | --- |
| admin | the admin | tags, bans, hiding, closing, and that the issuer may admit members |
| issuer | the admin, or a bot; there can be several | the certificate of each member |
| page | the admin | the webUI |
| member | each member | their posts and votes |

The first three stay separate. Then one of them can live somewhere else later, for example the issuer
key with a shop, without putting the others at risk. None is derived from another.

**No secret key is ever in a contract or in the webUI.** Everything in a box is public. A contract signs
nothing. It only checks, and needs only public keys for that.

Three signatures travel with a post, and each answers one question:

```
admin  -> issuer   "this issuer may admit members"     the approval
issuer -> member   "this is a member, since this day"  the certificate
member -> post     "I wrote this"
```

Each board has an admin key of its own. Its public half is what names the board.

## How the admin signs

The secret keys stay on a computer without a network, each in an `ssh-agent` of its own. On Qubes,
split-ssh passes them on, and Qubes asks before each use:

```
qubes.SshAgent +freechan_admin  <online qube> <vault> ask default_target=<vault>
qubes.SshAgent +freechan_issuer <online qube> <vault> ask default_target=<vault>
qubes.SshAgent +freechan_page   <online qube> <vault> ask default_target=<vault>
```

Tried on 27 December 2026 with a real split-ssh, on a private network: every action of `freechan-admin` but
`send`, a no in the window of Qubes, and the theft of an issuer key, from the ban to a new issuer. The thief's
member lost their post and could write no more, the others kept theirs, and the board kept its address.

Qubes does not show what is being signed, so `freechan-admin` belongs on a computer that is used for
nothing else. The admin accepts this risk. Three agents, and not one, so that a yes for a ban cannot be
used to sign a webUI: one with the highest possible version could never be replaced. `freechan-admin`
counts the versions of the webUI.

Members can do the same: a client in a terminal or in Emacs can sign posts through an agent, and never
sees the secret key.

## Signatures

Posts, votes and everything that the admin signs carry the signatures of `ssh-keygen -Y`. Each kind
has a namespace of its own (`-n`), so a signature for one purpose is worth nothing for another:

```
$ ssh-keygen -Y sign -n freechan-ban -f admin.pub ban
$ ssh-keygen -Y verify -f signers -I admin -n freechan-tags -s ban.sig < ban
Couldn't verify signature: namespace does not match
```

Such a signature has about 180 bytes, but all except 64 are known already: the public key, the namespace and
fixed words. A box stores the 64, and rebuilds the rest to check it.

The hash is always SHA-512. A signature that was made with another one is refused.

What is signed stays ours, because no standard says what a post is. It starts like this:

```
board        the public key of the admin
approval     the day when the admin approved the issuer, and the admin's signature
certificate  the 104 bytes that travel with the post, see below
issuer       the public key of the issuer who admitted the author
then         author, date, title, tags, text and so on, in a fixed order
```

Votes start in the same way. Without `board`, a post would also be genuine on any other board whose admin
approves the same issuer. Without `issuer`, a thief with one stolen issuer key could put certificates of
their own on the posts of everybody. A ban of that key would then remove those posts too. Without
`certificate`, such a thief could change since when the members of that issuer have their keys, on every post
of theirs, also after the ban. Without `approval`, anyone could do the same if the admin ever approved an
issuer twice.

The webUI is signed in the same way: its version, then the packed files. An agent takes at most 256 KB, but
such a signature covers only a hash of the text, so its size does not matter.

## Certificates

A certificate says that a key belongs to a member, and since which day. The issuer makes it from the
public key alone:

```
$ ssh-keygen -U -s issuer.pub -I freechan -n member -O clear -V 20261227Z:forever member.pub
```

`-U` takes the issuer's secret key from the agent. The `Z` means UTC: without it, the certificate would
show the time zone of the admin to everyone. The result, `member-cert.pub`, is not secret, and travels with
every post.

These fields are always the same: Ed25519 keys, serial 0, the key ID `freechan`, the principal `member`, no
options and no end. The day starts at midnight in UTC. A box refuses anything else, and a client checks it
when a member logs in, so that nobody finds out only at their first post.

A certificate has about 300 bytes, of which a post must carry 104: a random number (32), the day (8) and the
signature (64). The rest is always the same, or known from the post.

In a box, keys and signatures are written as bytes. As lists of numbers they would take twice the room
(measured).

To check a post with OpenSSH alone, knowing only the issuer, the signature must contain the certificate
(`-Y sign -f member-cert.pub`). The 64 bytes are the same with it and without it.

## The SkeletonKey

The member's secret key, and the certificate for it. As files these are two, as OpenSSH wants them. For
the webUI they are one text, to paste:

```
-----BEGIN OPENSSH PRIVATE KEY-----
...
-----END OPENSSH PRIVATE KEY-----
-----BEGIN SKELETONKEY CERTIFICATE-----
ssh-ed25519-cert-v01@openssh.com AAAA... zhoosughzuul.c6de3d
-----END SKELETONKEY CERTIFICATE-----
```

`ssh-keygen` and `ssh-add` accept the whole text as a secret key, because the frame of our own is below it. Above
it, they would refuse the file. A `-cert.pub` file for OpenSSH has only the line inside the frame.

A new member needs the issuer once:

1. The member's browser, with "New ID", or `ssh-keygen`, makes the key. The secret half stays with the member.
2. The public half goes to the bot in the board's room on River, which signs it, or to the admin if the board has no room.
3. The certificate comes back.

"New ID" takes its random numbers from the browser. Members may make another key until they like the name. The page
shows the public half only after they say that they saved the secret one, and keeps nothing. The member adds the certificate below the
secret key, in the same file: together they are the SkeletonKey, which "Import ID" takes. Without a certificate it shows the public half again.

The admin can also make the whole SkeletonKey and hand it out. That is simpler, but then the admin has
seen the secret.

## Staying logged in

"Import ID" gives the SkeletonKey to `skeletonkey-delegate`, a small program of ours in the member's own Freenet node.
Freenet calls such a program a delegate. It keeps the key, and signs for the webUI, until "Log out" removes it. It
does nothing else: it keeps no settings and no unsent posts. No contract and no post is different because of it.

- **The login belongs to the node**, not to the browser. All tabs share it, and everyone who uses that computer
  can write as the member. The window "Import ID" says so. What a member was writing stays in its tab when another tab
  logs out, and comes back when the same member logs in there. When the node restarts, Freenet loads the page again, and it is lost.
- **It obeys only the webUI of its own board**: its settings are the address of that webUI, and Freenet tells it which page
  asks. So each board has a login of its own, with one member at a time.
- **It gives the key back only after a yes.** Before "Export ID", Freenet itself asks the member, above the page and out
  of its reach, and takes silence for a no after 60 s. Signing a post or a vote never asks.
- **It signs only in the form of `ssh-keygen -Y`, and only in a namespace of freechan.** So a signature from it opens no SSH server,
  and is worth nothing for git.
- **It never replaces the key of another member.** That one has to log out first, and is then asked about a copy. "Export ID" and
  "Log out" also say which member they mean, because another tab may have logged in somebody else.
- "Log out" first says that the key will be gone, because a member without a copy can never write under that name again.

It protects a member from other pages in Freenet, and partly from a false webUI, published with a stolen page key: that could
sign while it is open, but would have to ask for the key itself. It does **not** protect from programs on the
member's own computer, which can pretend to be our page. The key is encrypted on the disk, but what opens it lies
beside it, so a copy of Freenet's data is enough to write as the member. Whoever uses somebody else's node hands
their key to its owner (read in the source, not tested).

**The built file must hardly ever change**: `delegates/built/skeletonkey-delegate.wasm` is in the repository, because another one is another delegate,
which starts without the key. If it must change, the new page has to ask the old delegate for the key as "Export ID" does,
give it to the new one after a yes, and then remove it from the old one. The question already fits that case.
This is not built, because there is no older delegate yet.

River, Mail, Ghost Keys, Delta and Raven keep their keys in the same way, also without asking (read in their code).

## More than one issuer

A board can have several issuers at the same time, each with a key of its own: one for the admin's own hand,
and one for each bot or shop. Their members are equal on the board. An issuer can only admit members, not
ban, hide, or approve another issuer. If one key is stolen, the others go on as before.

A new one can start at any time, without new addresses, because the settings of a box name only the admin, and
each post carries the admin's approval of its issuer, with a day. `docs/launch.md`, "A second issuer", has the steps.

Clients take the approvals from the settings in the webUI. So after approving an issuer, publish the webUI
again: before that, its members cannot log in there. Their posts are genuine in every box at once.

An SSH certificate cannot certify another one, so the approval is a text that the admin signs with
`ssh-keygen -Y`, in a namespace of its own.

## When an issuer key is stolen

If an issuer key is stolen, the admin bans it like a member. A box asks whether the author or their issuer
is banned. The ban has one more field, the members to keep:

```
ban     the stolen issuer key
keep    the public keys that this issuer really admitted
```

The thief's members are out, and the others stay, with all their posts. This works only if the admin has a
list of the public keys that were certified, in a place where the thief cannot change it. `freechan-admin`
keeps that list for the keys that it certifies, in the folder `issued`. For a bot, copy its list now and then,
and keep the older copies too, because a thief can change the list. In a box, `keep` costs 32 bytes for each
member, but only once such a ban exists.

A thief can write any day into a certificate. So a client shows the later one of the certificate and the
approval as "member since".

## Bans must travel

Boxes know nothing of each other. A box that is made after a ban has never heard of it. So a client takes
the bans from the front page along: to a box that lacks them, and into each box that it makes. This matters
more with issuers, because a stolen key can make members without end, and they could fill a thread and push
out the replies of others for good.

## How people get in

No blind signatures: a shop that takes Monero and keeps no names learns nothing that is worth hiding
from it.

- **In a chat room on River**, whose link is in the settings of the board: someone sends a public key, and a bot sends the
  certificate back. Neither is secret. But a member's name is worked out from the public key, so whoever
  reads the room can link the two. River suggests a random name there, and "New ID" says to keep it.
- **By hand**, from the admin, for friends.
- **Not built yet:** the bot does it for a payment in Monero. It then holds an issuer key and a view key, never the admin key or
  one that can spend. Members must be able to tell it from a false bot that posts its own address.
- **SkeletonKeys made in advance**, for a shop to hand out, also work. But their secrets have been on
  other computers, so they must never be used to log in anywhere.

Members should use a key for freechan alone in any case. Some sites show the public SSH keys of their
users, and that would tell who a member is.

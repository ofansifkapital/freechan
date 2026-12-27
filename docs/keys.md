# Keys, signatures and certificates

**Decided on 27 December 2026, not built yet.** Until then `docs/design.md`, "Keys", says how it works
today. This comes before the launch, because it changes every address.

The principle: use what OpenSSH has, and add nothing of our own that we would have to maintain. All
commands here were tried with OpenSSH 10.0 and throwaway keys.

## Who has which key

All are ordinary Ed25519 SSH keys, made with `ssh-keygen`.

| Key | Who has it | What it signs |
| --- | --- | --- |
| admin | the admin | tags, bans, hiding, closing, and that the issuer may admit members |
| issuer | the admin | the certificate of each member |
| page | the admin | the webUI |
| member | each member | their posts and votes |

The first three stay separate. Then one of them can live somewhere else later, for example the issuer
key with a shop, without putting the others at risk. None is derived from another.

**No secret key is ever in a contract or in the webUI.** Everything in a box is public. A contract signs
nothing. It only checks, and needs only public keys for that.

## How the admin signs

The secret keys stay on a computer without a network, in an `ssh-agent`. On Qubes, split-ssh passes the
agent on, and Qubes asks before each use. It does not show what is being signed, so `freechan-admin`
belongs on a computer that is used for nothing else. The admin accepts this risk. `freechan-keys` goes
away.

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

Such a signature has 178 bytes, but all except 64 are known already: the public key, the namespace and
fixed words. A box stores the 64, and rebuilds the rest to check it.

What is signed stays ours: the author, date, title, tags and text of a post, in a fixed order. No
standard says what a post is.

The page key is the exception. It signs bare bytes, because the contract that Freenet has for websites
wants that. An agent can do this too.

## Certificates

A certificate says that a key belongs to a member, and since which day. The issuer makes it from the
public key alone:

```
$ ssh-keygen -U -s issuer.pub -I freechan -n member -O clear -V 20261227:forever member.pub
```

`-U` takes the issuer's secret key from the agent. The result, `member-cert.pub`, is not secret, and
travels with every post. OpenSSH then checks the whole chain by itself, knowing only the issuer's
public key, and refuses a certificate from anybody else, or one that was changed.

It has about 300 bytes, of which a post must carry 104: a random number (32), the day (8) and the
signature (64). The rest is always the same, or known from the post.

## The SkeletonKey

The member's secret key, and the certificate for it. As files these are two, as OpenSSH wants them. For
the webUI they are one text, to paste.

A new member needs the issuer once:

1. The member's browser, or `ssh-keygen`, makes the key. The secret half stays there.
2. The public half goes to the admin, who signs it.
3. The certificate comes back.

The admin can also make the whole SkeletonKey and hand it out. That is simpler, but then the admin has
seen the secret.

## Open

- Replacing a stolen issuer key without moving the board. Today its certificate is in the settings of
  every box, and so in every address. An SSH certificate cannot certify another one, so the admin's word
  for the issuer must be a signed text.
- Certificates signed by a program that is online, for a shop, without it learning who gets which.
- Not tried: a real split-ssh, checking any of this in a contract, and how much it adds to the webUI.

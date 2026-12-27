# Starting a board, and running it

Two computers take part. The **vault** has the keys and never goes online. The **online** one has a
Freenet node and `freechan-admin`, and is used for nothing else. On Qubes these are two qubes.

`freechan-admin` never sees a key of the board. For each signature it asks an `ssh-agent` in the vault,
and Qubes asks you. `docs/keys.md` says why. Started without anything, it prints how to use it.

## The keys

Nobody can replace them, so keep a copy that is also offline.

| Key | What someone with it can do |
| --- | --- |
| `admin` | set tags, hide, ban and close; approve issuers |
| `issuer` | make any number of SkeletonKeys, until it is banned |
| `page` | replace the webUI for everyone, also with one that steals SkeletonKeys |

## Starting a board

Nothing before step 6 reaches Freenet, so until then every mistake can be undone.

1. **Online, build.** In a clone of `master` without changes:

   ```
   cargo install wasm-bindgen-cli --version 0.2.131
   tools/build.sh contracts contracts/built
   git status --short
   tools/build.sh tools ~/freechan-programs
   export PATH=~/freechan-programs:$PATH
   ```

   The last line makes `freechan-admin` work by its name. It counts only for this terminal.

   `git status` must print nothing. If it names a contract, this computer builds another file, and
   every box would get another address. Stop and find out why.

   Before the real launch, build the programs and the webUI on a second computer too, and compare
   them with `sha256sum`. The files are the same on both (tested in two folders, not yet on two
   computers).
2. **In the vault, make the keys**, each with a passphrase of its own:

   ```
   mkdir --verbose ~/board-keys && cd ~/board-keys
   for key in admin issuer page; do ssh-keygen -t ed25519 -C $key -f $key; done
   ```

   Copy only the three `.pub` files to a folder on the online computer, here `~/board-keys`.
3. **Online, write the settings.** The name and the motto can change later. The short name is part
   of every address, so it cannot.

   ```
   freechan-admin start ~/board 127.0.0.1:7509 ~/board-keys contracts/built \
       "<name>" "<motto>" <short name>
   ```

4. **Connect the agents.** Each key has an agent of its own in the vault, and `freechan-admin` looks for
   them at `~/board/admin.agent`, `~/board/issuer.agent` and `~/board/page.agent`. With split-ssh, make
   these three links to its sockets, for example:

   ```
   ln --symbolic --verbose <socket of freechan_admin> ~/board/admin.agent
   SSH_AUTH_SOCK=~/board/admin.agent ssh-add -l
   ```

   The second line must show one key: the one in `~/board/admin.pub`. (Tested with agents on one computer,
   not yet with split-ssh.)
5. **Approve the issuer, and build the webUI**, in this order, because the webUI contains the approval:

   ```
   freechan-admin approve ~/board ~/board/issuer.pub
   tools/build.sh page ~/board
   ```

6. **Send the tags.** This makes the front page.

   ```
   freechan-admin tags ~/board <tag> <tag> ...
   ```

7. **Send the webUI**: `freechan-admin page ~/board`. It prints the address, which is
   also in `~/board/address`.
8. **Look at it** through another node, on another computer.
9. **Start `freechan-annals`** on the server that is always on. `tools/freechan-annals.service` says
   how. It needs `~/freechan-programs/freechan-annals` and `~/board/board.json`.
10. **Let members in**, as below, and tell them the address.

Keep a copy of `~/board`. It has no secrets except in `skeletonkeys`, but nothing else knows whom you
admitted (`issued`), which webUI was the last (`page.version`), and what you signed (`sent`).

## Letting members in

```
freechan-admin certify ~/board "ssh-ed25519 AAAA..."   for a key that they made
freechan-admin members ~/board 10                      whole SkeletonKeys, in ~/board/skeletonkeys
```

`certify` prints a certificate. The member puts it below their secret key, and that text is their
SkeletonKey:

```
-----BEGIN OPENSSH PRIVATE KEY-----
...
-----END OPENSSH PRIVATE KEY-----
ssh-ed25519-cert-v01@openssh.com AAAA... freechan
```

The secret key must have no passphrase, or the webUI cannot read it. With `members`, delete each file once
you have handed it out: whoever has it can post as that member.

## Running it

```
freechan-admin tags  ~/board <all tags>            the whole list, not only the new ones
freechan-admin hide  ~/board <link> "<reason>"     everyone can read the reason
freechan-admin ban   ~/board <link> "<reason>"     the author of this post
freechan-admin close ~/board <link>
freechan-admin page  ~/board                       after tools/build.sh page ~/board
```

Each shows what will happen and asks. After your `yes` it has the agent sign, keeps the result in
`~/board/sent`, sends it to every box that needs it, and reads each again. If it says "NOT FINISHED", it also
prints the command to send the same again. That is always safe.

A `<link>` is what the webUI shows in the address bar for a post or a thread. Put it in quotes.

- **"not found"** is no failure. Anyone can put a thread in the lists that does not exist. But if it
  should exist, send the file again later. `freechan-admin` remembers every thread that it has heard
  of.
- **A ban reaches the boxes that exist today.** Members' webUIs bring it to newer ones when they post
  there. To be sure, and after bringing back a tag that you had removed, send all bans and hidden posts
  again now and then: `freechan-admin send ~/board ~/board/sent/ban-*`, and the same with `hide-*`.
- **"done"** means that your own node has the change. It passes it on to the others by itself. To be
  sure, look through another node.
- **Closing** keeps the replies that this computer sees at that moment. One that is still on its way is
  lost.

## When the issuer key is stolen

First the ban, because until then the thief can go on.

1. Put the old key aside: `mv --verbose ~/board/issuer.pub ~/board/stolen.pub`
2. Find the list of those whom you really admitted: `ls ~/board/issued`. There is one file for each issuer
   that you had, with one line for each member. The newest is the one you used last. Compare it with a copy,
   in case the thief could reach it.
3. Ban the old key. Everyone it admitted is out, except those in the list:

   ```
   freechan-admin ban-issuer ~/board ~/board/stolen.pub ~/board/issued/<file> "<reason>"
   ```

   It shows the key, how many members stay, and warns when someone whom you admitted is not in the list.
4. In the vault, make a new issuer key. Copy its `.pub` file to `~/board/issuer.pub`, and connect its agent.
   Then approve it, and build and send the webUI, as in steps 4, 5 and 7 above.

If the list lacked someone, add their line and do step 3 again. The newest list counts, but posts that were
deleted come back only when someone sends them again.

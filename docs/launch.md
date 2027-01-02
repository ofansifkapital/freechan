# Starting a board, and running it

Two computers take part. The **vault** has the keys and never goes online. The **online** one has a
Freenet node and `freechan-admin`, and is used for nothing else. On Qubes these are two qubes.

Everything about a board is in one folder on the online computer, and `~/freechan-admin/programs` has the
programs for all boards. Choose a name for the folder, and begin with this line in every new terminal. On this
page, `${board}` is that folder:

```
board=~/freechan-admin/testchan
```

`freechan-admin` never sees a key of the board. For each signature it asks an `ssh-agent` in the vault,
and Qubes asks you. `docs/keys.md` says why. Started without anything, it prints how to use it.

## The keys

Nobody can replace them, so keep a copy that is also offline. Make new ones for each board, also for a test: a webUI that is signed for
one address is valid at every address of the same page key.

| Key | What someone with it can do |
| --- | --- |
| `admin` | set tags, hide, ban and close; approve issuers |
| `issuer` | make any number of SkeletonKeys, until it is banned |
| `page` | replace the webUI for everyone, also with one that steals SkeletonKeys |

## Starting a board

Nothing before step 7 reaches Freenet, so until then every mistake can be undone.

1. **Online, build.** In a clone of `master` without changes:

   ```
   cargo install wasm-bindgen-cli --version 0.2.131
   tools/build.sh contracts contracts/built
   git status --short
   tools/build.sh tools ~/freechan-admin/programs
   ```

   Wherever this page or the program itself says `freechan-admin`, type `~/freechan-admin/programs/freechan-admin`.

   `git status` must print nothing. If it names a contract, this computer builds another file, and
   every box would get another address. Stop and find out why.

   Before the real launch, build the programs and the webUI on a second computer too, and compare
   them with `sha256sum`. The files are the same on both (tested in two folders, not yet on two
   computers).
2. **In the vault, make the keys.** Each gets a folder of its own, because the package `qubes-split-ssh`
   starts one agent for each folder:

   ```
   for key in admin issuer page; do
       mkdir --parents --verbose ~/.ssh/identities.d/freechan_${key}
       ssh-keygen -t ed25519 -C ${key} -f ~/.ssh/identities.d/freechan_${key}/${key}
   done
   ```

   An agent loads its folder once, when it starts. It skips a key that is not there yet or has a passphrase,
   and does not say so. `split-ssh add freechan_admin` loads it later.

   Another word than `freechan` is fine too, for example to tell two boards apart. Then write it in place of
   `freechan` in every `freechan_...` on this page and in the policy. Keep `admin`, `issuer` and `page`.

   Copy only the three `.pub` files to the online computer, into `${board}`. Make that folder first, with
   `mkdir --parents --verbose ${board}`. There they must be called `admin.pub`, `issuer.pub` and `page.pub`.
3. **Choose the number of the webUI.** Its address is a hash of three things: `contracts/built/page.wasm`, the page key, and a
   number in the file `page.number`. The number changes nothing else. If any address will do, take 0:

   ```
   echo 0 > ${board}/page.number
   ```

   For an address that starts with a word, a program tries one number after another. It needs `page.wasm` and `page.pub`, and
   never a secret key. So the order is: the final `page.wasm`, then the page key, then the search. If one of the first two
   changes later, the number is worthless. Keep a copy of the number: without it, nobody can publish a webUI at that address.
4. **Online, write the settings.** The name and the motto can change later. The short name is part
   of every address, so it cannot.

   ```
   freechan-admin start ${board} 127.0.0.1:7509 ${board} contracts/built \
       "<name>" "<motto>" <short name>
   ```

   It prints the address that the webUI will have. If you searched for a word, look for it there, before you go on. If it is not
   there, one of the three things in step 3 is not the one that the search had. Repair that, delete `${board}/board.json`, and do this step again.
5. **Connect the agents.** If your vault does not start an agent for each folder by itself already, add this
   to its `/rw/config/rc.local`, and restart it:

   ```
   for key in admin issuer page; do systemctl start split-ssh-agent@freechan_${key}.service; done
   ```

   Do not start them in two ways: one that started before its key was there stays empty.

   In dom0, add the three lines from `docs/keys.md` to the policy. In the online qube, write the name of the
   vault in `/rw/config/split-ssh-vault`, add this to `/rw/config/rc.local`, and restart that qube:

   ```
   for key in admin issuer page; do systemctl start split-ssh-forwarder@freechan_${key}.service; done
   ```

   Its sockets are now in `~/.split-ssh`. Open a terminal in the clone again, and tell `freechan-admin` where
   they are:

   ```
   for key in admin issuer page; do
       ln --symbolic --verbose ~/.split-ssh/freechan_${key}.sock ${board}/${key}.agent
       SSH_AUTH_SOCK=${board}/${key}.agent ssh-add -l
       ssh-keygen -l -f ${board}/${key}.pub
   done
   ```

   Qubes asks three times. For each key, the last two lines must show the same fingerprint. (Tested with
   version 1.1.0 of the package. The lines for `rc.local` are not tried yet.)

   From now on, read the name of the agent in each window of Qubes. `certify` and `members` use `issuer`,
   `page` uses `page`, `send` and `room` use none, and everything else uses `admin`. Say no to a window that names
   another key, or that you did not expect. Then nothing is signed, and nothing is sent.
6. **Approve the issuer, and build the webUI**, in this order, because the webUI contains the approval. The command in the middle is
   only for a board whose bot certifies keys in a room on River: "New ID" then leads to that room, and otherwise to you. The link is
   in "Room details" there.

   ```
   freechan-admin approve ${board} ${board}/issuer.pub
   freechan-admin room ${board} "https://freenet.org/open#raAq.../?room=DBrn..."
   tools/build.sh page ${board}
   ```

7. **Send the first tags.** This makes the front page. It says that it found no earlier list, which is right here.

   ```
   freechan-admin tags ${board} <tag> <tag> ...
   ```

8. **Send the webUI**: `freechan-admin page ${board}`. It prints the address, which is
   also in `${board}/address`.
9. **Look at it** through another node, on another computer.
10. **Let members in**, as below, and tell them the address, and how to recognize it.

Keep a copy of `~/freechan-admin`. It has no secrets except in `skeletonkeys`, but nothing else knows whom you
admitted (`issued`), which webUI was the last (`page.version`), and what you signed (`sent`).

## What members compare

Anyone can put a copy of the webUI at an address of their own, and let it steal SkeletonKeys. A word at the start of the address
does not stop them: with a good graphics card, another address with the same word takes minutes. So tell members:

- Before you paste your SkeletonKey, compare **the word and the five characters after it** with the address that you were given, also
  which letters are capitals. To get all of that right would take a thousand such cards hundreds of years (calculated, for a word of seven letters). If the address starts with a
  digit or a capital from A to H, compare eight characters after the word: such addresses are easier to find.
- Your node remembers your login. If a page that you use suddenly asks for "Import ID", look at the address first.

## Letting members in

```
freechan-admin certify ${board} "ssh-ed25519 AAAA..."   for a key that they made
freechan-admin members ${board} 10                      whole SkeletonKeys, in ${board}/skeletonkeys
```

Qubes asks once for each member. `certify` is better, because then you never have their secret:

1. In the webUI, the member clicks "New ID", takes an ID, saves the secret key, and sends you one line:
   `ssh-ed25519 AAAA... zhoosughzuul.c6de3d`. If the board has a room, the line starts with `/skellybot sign`: leave that out.
2. Put that line in quotes after `certify`. It prints a certificate in a frame, with the member's name. Compare
   the name with the one in the line, which anyone could have changed.
3. Send them the whole certificate. They add it below their secret key, in the same file: together they are the SkeletonKey.
   Then they click "Import ID", and choose that file.

On Linux or macOS, a member can also make the key without the webUI. Without `-C ""` it would name their account and
their computer. `freechan` is the secret key, and the line for you is in `freechan.pub`:

```
ssh-keygen -t ed25519 -N "" -C "" -f freechan
```

The secret key with the certificate below it is their SkeletonKey:

```
-----BEGIN OPENSSH PRIVATE KEY-----
...
-----END OPENSSH PRIVATE KEY-----
-----BEGIN SKELETONKEY CERTIFICATE-----
ssh-ed25519-cert-v01@openssh.com AAAA... zhoosughzuul.c6de3d
-----END SKELETONKEY CERTIFICATE-----
```

A key is certified only once: with a second certificate, a member could not change the votes they gave under the first. So
`certify` refuses a key that this issuer has admitted already. Whoever lost the certificate still has it in each of their posts, but no
command takes it from there yet. Without posts, they make a new key and lose nothing.

The secret key must have no passphrase, or the webUI cannot read it. With `members`, delete each file once
you have handed it out: whoever has it can post as that member.

### A second issuer

Someone else, such as a bot on another computer, can admit members with an issuer key of their own.
`docs/keys.md`, "More than one issuer", says what that key can do.

1. There, make the key: `ssh-keygen -t ed25519 -C issuer -f issuer`
2. Copy its public half to `${board}/<its name>.pub`. Approve it, and publish the webUI, or its members cannot log in:

   ```
   freechan-admin approve ${board} ${board}/<its name>.pub
   tools/build.sh page ${board}
   freechan-admin page ${board}
   ```

3. Give the other computer a small folder. From `${board}`: `admin.pub`, `page.pub`, `node` and `board.json`. Its own:
   `issuer.pub`, and `issuer.agent`, the socket of an `ssh-agent` that has the key.
4. There, `freechan-admin certify <folder> "ssh-ed25519 AAAA..."` now works, without a Freenet node. (Tested.) For a
   Raspberry Pi, `tools/build.sh tools` makes a `freechan-admin` too, in `raspberry-pi`. (Tested on a Raspberry Pi 4.)
5. Copy its `issued` often, and keep the older copies too. After a theft, that list says who stays.

## The admin's duties

The boxes limit what one key can do, but no program can tell a flood from a lively evening. That is the admin's
work, and a board needs an admin who looks in often:

- **Watch for floods, and for posts with false dates.** Only the author sets the date of a post. With dates in the future, a few
  keys together can fill the front page. With old dates, they can push honest replies out of a thread.
- **Ban those keys, soon.** A ban removes what they wrote. It does not bring back the replies that they pushed out: those are
  gone, unless some copy still has them.
- **Ban impostors.** That is whoever takes the chosen name of a known member, or has searched for a key with the same word in its
  name, such as `zhoosughzuul`. Such a search takes only hours. So look at the last six characters too: in `zhoosughzuul.c6de3d` and
  `zhoosughzuul.41b09f` they differ, so these are two members. To get those right as well would take hundreds of years (calculated).
- **When a thread must go from sight**, such as one with a forbidden picture: copy its link, ban the author, then `hide` its first post.
  A ban alone takes the thread off the lists only if nobody else replied, and whoever has the link still sees it. `hide` takes one post at a time.
  A ban does not take threads off the page of their author, so look there for more, and hide each. If only that page still shows a post, add
  the link of the page after the reason. Then open the page: that brings the change there.
- **If it goes on, raise the price of a SkeletonKey, or stop issuing them.** This is the real defence, because each attack
  needs new keys.
- **Close full threads.** With 500 posts, a thread takes no more replies with honest dates, and people start a new one. Until you
  close it, old dates can still push replies out. Nobody tells you: the webUI says so in the thread. After `freechan-admin close`, nothing can change the replies any more, except a ban.

## Running it

```
freechan-admin tags       ${board} <tag> <tag> ...       adds these tags
freechan-admin remove-tag ${board} <tag>
freechan-admin hide       ${board} <link> "<reason>"     everyone can read the reason
freechan-admin ban        ${board} <link> "<reason>"     the author of this post
freechan-admin close      ${board} <link>
freechan-admin room       ${board} "<public link>"       where a bot certifies keys. Without a link: nowhere
freechan-admin page       ${board}                       after tools/build.sh page ${board}
freechan-admin move       ${board} <contracts>           see "Moving to new contracts"
```

Each but `room` shows what will happen and asks. After your `yes` it has the agent sign, keeps the result in
`${board}/sent`, sends it to every box that needs it, and reads each again. If it says "NOT FINISHED", it also
prints the command to send the same again. That is always safe: of two bans of the same key, it sends only
the newer one.

A `<link>` is what the webUI shows in the address bar for a post or a thread. Put it in quotes.

- **Tags** are one signed list, and the newest list counts. So `freechan-admin` starts from the newest that
  Freenet or `${board}/sent` has. If it finds none on a board that has tags, say no: it would remove them all.
- **"not found"** is no failure. Anyone can put a thread in the lists that does not exist. But if it
  should exist, send the file again later. `freechan-admin` remembers every thread that it has heard
  of.
- **A ban reaches the lists, the threads and the reputation box, as they are today.**
  The page of the member gets it when somebody opens that page.
  It also removes the member's votes there. Members' webUIs bring it to newer ones when they post
  there. To be sure, and after bringing back a tag that you had removed, send all bans and hidden posts
  again now and then: `freechan-admin send ${board} ${board}/sent/ban-*`, and the same with `hide-*`.
- **"done"** means that your own node has the change. It passes it on to the others by itself. To be
  sure, look through another node.
- **Closing** keeps the replies that this computer sees at that moment. One that is still on its way is
  lost.

## Moving to new contracts

A change to a contract, even a small one, gives its boxes new addresses. The posts come along by themselves:
`docs/design.md`, "Moving to new contracts", says how. New contracts must read the old format and accept the old posts. A box
that a client cannot read is missing from the page, and a ban fails. `tools/test-board.sh move` keeps the rules,
so try a real change on a copy of a board that was made before it.

After a move, a command of `freechan-admin` may carry the front page or a thread before it asks you. That
sends only what was public already.

1. Write down the address of the webUI. It must be the same after the move:

   ```
   cat ${board}/address
   ```

2. Copy the folder of the board, and the programs. The next steps change both, and until step 5 you can go back with these copies:

   ```
   cp --recursive --verbose ${board} ${board}.before-move
   cp --recursive --verbose ~/freechan-admin/programs ~/freechan-admin/programs.before-move
   ```

3. Build the new contracts and commit them, and build the programs from the same source:

   ```
   tools/build.sh contracts contracts/built
   git status --short
   tools/build.sh tools ~/freechan-admin/programs
   ```

   If the new contracts were committed already, `git status` must print nothing. If it names a contract, this computer builds
   another file than the one that was tested. Stop and find out why.
4. Take the contracts for the board. This changes only `${board}`:

   ```
   freechan-admin move ${board} contracts/built
   ```

5. Build the webUI and send it. The first command needs `wasm-bindgen`, as in "Starting a board". Until you say yes to the second one, nobody
   notices anything:

   ```
   tools/build.sh page ${board}
   freechan-admin page ${board}
   ```

   The address that it prints at the end must be the one from step 1.
6. Open the front page and a few threads, and leave the tab open for two minutes. That carries them. Freenet
   needs a minute to be sure that a new box is not there yet.

A page that is open loads the new webUI by itself, after a countdown, and whoever is logged in stays logged in. While something could be lost, such as
text that is not sent, it only says that there is a new version, until the member sends it or clicks "Reload".

The webUI stays at its address because its own box keeps its rules, `${board}/contracts/page.wasm`. `move` never
replaces that file. The one in `contracts/built` is only for new boards.

## Another address for the webUI

Another `page.wasm`, page key or number gives the webUI another address. The threads stay where they are, and both addresses show the same
board. Logins and kept threads belong to the address, so members use "Import ID" and "Keep" once more. Tell them to save their
SkeletonKey first.

1. Copy the folder, and work in the copy from now on. Only one of the two can know everyone whom you admit and ban:

   ```
   cp --recursive --verbose ${board} <new folder>
   board=<new folder>
   ```

2. Change what gives the address, such as:

   ```
   cp --verbose contracts/built/page.wasm ${board}/contracts/
   echo <number> > ${board}/page.number
   ```

3. Build the webUI, and send it. Before you type `yes`, compare the address in the question: it must be the new one, with your word
   if you searched for one. Once sent, nobody can take it back:

   ```
   tools/build.sh page ${board}
   freechan-admin page ${board}
   ```

4. Open the new address, and look for a thread that you know.

The old address goes on showing the board, with the webUI that it has. That one does not learn of a new issuer or new contracts. A folder
from before `page.number` needs the `freechan-admin` of that time to publish there again.

## When the issuer key is stolen

First the ban, because until then the thief can go on. If `freechan-admin ban` says that an author has the
key of an issuer, that key was stolen too.

1. Put the old key aside: `mv --verbose ${board}/issuer.pub ${board}/stolen.pub`
2. Find the list of those whom you really admitted: `ls ${board}/issued`. There is one file for each issuer
   that you had, with one line for each member. The newest is the one you used last. Compare it with a copy,
   in case the thief could reach it.
3. Ban the old key. Everyone it admitted is out, except those in the list:

   ```
   freechan-admin ban-issuer ${board} ${board}/stolen.pub ${board}/issued/<file> "<reason>"
   ```

   It shows the key and how many members stay. It warns when someone whom you admitted is not in the list,
   and when this computer has no list for that key.
4. In the vault, put the old key aside, and make a new one in its place. The old one stays in `~/.ssh`, so that it
   is kept as safely as the others, but outside of `identities.d`, where it could get an agent again:

   ```
   stolen=~/.ssh/stolen-$(date +%F-%H%M)
   mkdir --verbose --mode=700 ${stolen}
   mv --verbose ~/.ssh/identities.d/freechan_issuer/issuer* ${stolen}/
   ssh-keygen -t ed25519 -C issuer -f ~/.ssh/identities.d/freechan_issuer/issuer
   split-ssh reload freechan_issuer
   ```

   Copy the new `issuer.pub` to `${board}/issuer.pub` on the online computer. The link to the agent is there
   already. These two must show the same fingerprint:

   ```
   SSH_AUTH_SOCK=${board}/issuer.agent ssh-add -l
   ssh-keygen -l -f ${board}/issuer.pub
   ```

   Then approve it, and build and send the webUI, as in steps 6 and 8 above.

If the list lacked someone, add their line and do step 3 again. The newest list counts, but posts that were
deleted come back only when someone sends them again.

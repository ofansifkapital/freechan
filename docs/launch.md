# Starting a board, and running it

Two computers take part. The **offline** one has the keys and never goes online. The **online** one
has a Freenet node. On Qubes these are two qubes, and `qvm-copy` carries files between them. What
arrives is in `~/QubesIncoming/<name of the other qube>/`.

- `freechan-keys` runs offline. It makes the keys, and signs requests.
- `freechan-admin` runs online. It never sees a key. It writes requests, and sends what comes back.

Each prints how to use it when started without anything.

## The keys

`freechan-keys new` makes a folder with these. Nobody can replace them, so keep a copy that is also
offline.

| File | What someone with it can do |
| --- | --- |
| `admin.key` | set tags, hide, ban and close; name another issuer for a new board |
| `issuer.key` | make any number of SkeletonKeys |
| `page.key` | replace the webUI for everyone, also with one that steals SkeletonKeys |
| `members/` | post as these members. Delete each file once you have handed it out |
| `page.version` | nothing. It keeps count of the versions of the webUI |
| `public.json` | nothing. This one goes to the online computer |

## Starting a board

Nothing before step 5 reaches Freenet, so until then every mistake can be undone.

1. **Online, build.** In a clone of `master` without changes:

   ```
   tools/build.sh contracts contracts/built
   git status --short
   tools/build.sh tools ~/freechan-programs
   ```

   `git status` must print nothing. If it names a contract, this computer builds another file, and
   every box would get another address. Stop and find out why.

   Before the real launch, build the programs and the webUI on a second computer too, and compare
   them with `sha256sum`: the keys are only as safe as the program that makes them. The files are
   the same on both (tested in two folders, not yet on two computers).
2. **Offline, make the keys.** Copy `~/freechan-programs/freechan-keys` there, and then:

   ```
   ./freechan-keys new ~/board-keys
   ```

   It prints today's date, which becomes a part of every address, so check it. Keep a copy of the
   folder. Copy only `~/board-keys/public.json` to the online computer.
3. **Online, write the settings.** The name and the motto can change later. The short name is part
   of every address, so it cannot.

   ```
   ~/freechan-programs/freechan-admin start ~/board 127.0.0.1:7509 <public.json> contracts/built \
       "<name>" "<motto>" <short name>
   ```

4. **Online, build the webUI**: `tools/build.sh page ~/board`.
5. **Send the tags.** This makes the front page. How a request travels is described below.

   ```
   ~/freechan-programs/freechan-admin tags ~/board <tag> <tag> ...
   ```

6. **Send the webUI**, in the same way: `~/freechan-programs/freechan-admin page ~/board`. When it
   is sent, its address is printed, and is also in `~/board/address`.
7. **Look at it** through another node, on another computer.
8. **Start `freechan-annals`** on the server that is always on. `tools/freechan-annals.service` says
   how. It needs `~/freechan-programs/freechan-annals` and `~/board/board.json`.
9. **Offline, make SkeletonKeys**: `./freechan-keys members ~/board-keys 10`. Hand them out,
   together with the address.

## A request

Everything that the admin does goes the same way:

1. Online, `freechan-admin` shows what will happen and writes a file in `~/board/requests/`.
2. Copy it to the offline computer, and run `./freechan-keys sign ~/board-keys <file>`. It shows the
   request again, and has checked that every post in it is genuine. Read it, type `yes`, and copy
   the `.signed` file back.
3. Online, `freechan-admin send ~/board <file>` says what the file does, sends it to every box that
   needs it, and reads each again. If it says "NOT FINISHED", send the same file again: that is
   always safe.

What the offline computer cannot know: whether the online one left something out of a list, for
example a reply that a ban deletes, or one that should stay in a closed thread.

The offline computer cannot judge a webUI. It only shows its fingerprint, which must be the one that
`freechan-admin page` showed.

```
freechan-admin tags  ~/board <all tags>            the whole list, not only the new ones
freechan-admin hide  ~/board <link> "<reason>"     everyone can read the reason
freechan-admin ban   ~/board <link> "<reason>"     the author of this post
freechan-admin close ~/board <link>
freechan-admin page  ~/board                       after tools/build.sh page ~/board
```

A `<link>` is what the webUI shows in the address bar for a post or a thread. Put it in quotes.

- **"not found"** is no failure. Anyone can put a thread in the lists that does not exist. But if it
  should exist, send the file again later. `freechan-admin` remembers every thread that it has heard
  of.
- **A ban reaches the boxes that exist today.** In a thread that starts later the member can still
  write, though no list shows it. So now and then, and after bringing back a tag that you had
  removed, send all bans and hidden posts again: `freechan-admin send ~/board ~/board/sent/*`.
- **"done"** means that your own node has the change. It passes it on to the others by itself. To be
  sure, look through another node.
- **Closing** keeps the replies that the online computer sees at that moment. One that is still on
  its way is lost.

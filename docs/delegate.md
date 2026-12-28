# Staying logged in: what was decided

Written on 28 December 2026 for the session on this. Nothing is built, but all choices are made. When it is built, the result
goes into `docs/keys.md`, and this file goes.

Today a member's SkeletonKey is only in the memory of the browser tab. Loading the page again logs them out. Freenet
can run a small program of ours in the member's own node, a **delegate**. It would keep the key and sign for the page.

## What is known

A throwaway delegate was tried in a real browser, on a private node with Freenet 1.0.0. Tested there:

- The key stays when the page loads again, and when the node restarts. Signing takes 9 ms.
- **No contract and no post changes.** The delegate made the same 64 bytes of signature as our code of today. So this
  can come after the launch without a move.
- It answers only our webUI. Another page on the same node, and a node on another computer, were refused.
- **It does not protect against programs on the member's own computer.** Such a program can load our page, take the
  token out of it, and then sign as the member, or get the key within a second. Freenet's own source says so too.
- The login belongs to the node, not to the browser. Everyone who uses that computer writes as this member.
- The key is encrypted on the disk, but what opens it lies beside it, unless the member sets their system up otherwise. A copy
  of Freenet's data was enough to be logged in as the member.
- Freenet can show a question of ours above the page, which the page can neither cover nor answer. It says no by itself after 60 s,
  and until then the delegate does nothing else.
- A changed delegate starts empty, and the old one still has the key. River and Ghost Keys let the page carry it over.

Read in the source, not tested: if a member uses somebody else's node through a tunnel, the owner of that node could take the
key. Without a delegate, the key never leaves the tab.

Better than today in one way: a false webUI, published with a stolen page key, can take the key of everyone who logs in now.
With a delegate it could still sign while it is open, but to get a stored key it would have to ask the member.

Not tested: Firefox and Safari, an ordinary website that tries to connect, and carrying a key from an old delegate
to a new one from start to end.

## Decided

It is called `freechan-delegate`, as `ghostkey-delegate`, `mail-delegate` and `chat-delegate` (River) are. It does one thing: it
keeps the SkeletonKey safe, and signs with it. It keeps no settings, such as "Live: off", and no unsent posts (the user, 28
December 2026).

When: after voting and the session on limits, because those change contracts and this does not. Before the launch if there is
time, otherwise after it (the user, the same day).
For whom: for everyone, without asking. An imported key stays in the node until "Log out", which removes it. The window "Import ID"
says so: "It stays in your Freenet node until you log out. Everyone who uses this computer can write as you until then." River,
Mail, Ghost Keys, Delta and Raven all keep keys in their delegate without asking (read in their code), and members should find
what they know (the user, the same day). It also leaves one way to log in, not two.

How many: one member for each board, as River has one identity for each room. Two boards are separate. To write as another member,
log out and import the other SkeletonKey. All tabs share the login, and logging out in one logs out all (the user, the same day).

When it asks: Freenet's own question appears only before "Export ID", as in Ghost Keys and Mail, never before a post, a vote or "Log
out". Before "Log out", our page asks whether the member has a copy of their SkeletonKey, because it is then gone from the node
(the user, the same day).

When the delegate itself changes, the new one starts empty. Then the new page asks the old delegate for the key, as "Export ID" does,
and Freenet asks the member once. After a yes, the page puts the key into the new delegate and removes it from the old one. After
a no, nothing is lost, and the member can say yes later or import their copy (the user, the same day). Mail and Ghost Keys ask too,
River and Delta do not (read in their code). The question must fit both cases, for example: "freechan wants to read your
SkeletonKey. Whoever gets it can write in your name for ever. Say yes only if you just clicked "Export ID", or if freechan was
just updated." A false webUI could claim an update, so the delegate should hardly ever change.

What it protects against: other pages and programs that run in Freenet. Harmful programs on the member's own computer are the
member's responsibility (the user, the same day).

The work is about one session: a delegate of 150 to 200 lines, signing in `client/` that waits for an answer, and login,
logout and export in the webUI. "Log out" must remove the key, because Freenet keeps old versions of what is overwritten.

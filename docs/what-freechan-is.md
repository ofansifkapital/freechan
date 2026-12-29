# What freechan is

Agreed between the user and Claude on 25 December 2026. If another document in this
repository disagrees with this one, this one is right.

freechan is software for running an imageboard: threads that start with a post, often
with an image or a video, followed by replies, tags and votes. People use it in their browser,
through a part we call the webUI. It is modelled on sofiechan, so it should feel like a
magazine, not like a cheap forum.

No company or central server holds a board. Its posts are kept on the computers of people
who run Freenet, so nobody can switch it off by closing one server. A board lasts while
some of those computers keep a copy. It does not live on by itself: a thread lives as long as somebody keeps it, with
the button "Keep". A thread that nobody keeps may disappear, and that is right.

We build freechan for one board, our own. The source is open, so anyone can start
another, but we do no extra work for that.

The webUI is one client among many. Any program can read, post and vote, as long as it
talks to a running Freenet and signs with a member's key.

## Who does what

- **Readers** need no key. They read on Freenet, or on an ordinary website that shows the
  same posts and cannot be used to post. If the website is blocked, the board carries on.
- **Members** have a key, called a SkeletonKey, and with it they post and vote. Anyone who
  pays for a key in Monero gets one. During the trial, the admin hands keys to friends.
  To post or vote, a member needs Freenet running, normally on their own computer.
- **The admin** runs the board: chooses the tags, hides posts and bans keys. A ban is
  permanent, and removes everything the member wrote, except the first posts of threads
  they started. The admin can stop giving out keys, or raise the price.
  A board needs an admin who is present: noticing floods and false dates, banning those who make them, and
  closing full threads are a person's work, and we do not try to replace it with rules.

## Masks

A board is a masked ball. What counts is whether an idea is good, not who said it.

- Every member has a name that comes from their key. They can choose another one, but the first
  always stands next to it, so nobody can pass for someone else.
- Everything done with one key is visibly by the same member, including votes: each is
  stored with the voter's key, even where the webUI does not show it.
- Members may say who they are. That cannot be undone for that key. A new key gives a new
  mask, but only for new posts. A lost key cannot be recovered.
- Freenet does not hide a member's internet address from the computers it connects to
  directly. Someone who needs that can run Freenet on a rented server.

## What cannot be undone

Hiding a post removes it from the webUI, but its text stays in the network's data. We know
of no way around this. Members should know it before they post.

## Not built yet

Today's code differs from this document in the ways below. Whoever builds one of these
removes it from the list in the same branch. When the list is empty, this section goes
too.

- A ban is not complete. Members' webUIs bring it to every box that they write to. But in a thread that
  starts after the ban, a banned member can still post until the ban arrives there, with a program that
  does not bring it. A ban can also miss an old thread that is on no list. The webUI hides the banned
  member's replies there and brings the ban, but other programs may still show them until then.
- The website design allows posting. It has to become read-only, in plain HTML that works
  without JavaScript.
- The webUI cannot make a key yet. A member who does not want the admin to see the secret part makes it
  with `ssh-keygen`. We want the member's own browser to do that.

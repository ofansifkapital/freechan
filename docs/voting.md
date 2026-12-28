# Voting: what to choose

Written on 28 December 2026 for the session on voting. Nothing here is built, but the three decisions are made. When all is
built, the result goes into `docs/design.md`, and this file goes.

Today a member's vote for or against a post is one signed record in the thread. The contracts take votes, and the
webUI has no buttons for them yet.

## What sofiechan does

Its program is not public, and its operator has never published the formula. This much is known:

- **A post starts at 2.** Its score is 2, plus the weight of all votes for it, minus the weight of all votes against
  it. This held for all 108 posts that an earlier agent read from the site in October 2026. Not checked again now.
- **Votes do not weigh the same.** The operator: "we assign voting power according to your merit as a poster (and
  other factors)", and "the overwhelming contributor to your merit is the consensus quality of your posts"
  ([thread 4432](https://sofiechan.com/p/4432), read again now).
- **Replies count too**: "you do in fact get reputation for getting replies. You just also get rep for votes."
- **Who votes early and as the others do later gains most**: "The early votes take the risk and get the reward."
- **What the score does**: posts with a low one are hidden at first, and good ones get attention. The operator calls this
  linear score "suspect", and thinks about one digit on a logarithmic scale.
- **What goes wrong there**: people use "hide" for "I disagree". The operator: "It's for deleting garbage, not cowardly
  passive-aggressive disagreement."
- **Members can be voted on too** ("endorse this user", "blackball this user"), and a second number for each post falls
  with its age. It probably sorts the front page. Both were read from the pages in October 2026, not checked again now.

Not known: how merit becomes weight, and how exactly that second number falls. So we can copy the idea, but not the
formula.

## Decision 1: how a vote is stored

**Decided by the user on 28 December 2026: ballots (A below), with these limits.**

| | limit |
| --- | --- |
| votes of a member in a thread, all on one ballot | 100 |
| ballots in a thread | 1,000 |

If there are more than 1,000 ballots, those of the members who joined first stay. "Member since" is signed by the issuer, so a
voter cannot fake it, unlike the date of a vote. A vote can be taken back, by a new ballot without it. A full thread would
hold about 4 MB of ballots and take less than 2 s to check (calculated from the table below; measure it once built).

What was known before the decision:

This is in the contract, so it must be settled before the launch. The problem today: each vote has a signature of its own,
and Freenet stops a check after 5 s. 40 members who vote on each of 500 posts make 20,000 votes.

Measured in Freenet 1.0.0 on this computer, in a thread with 500 posts. The ballots came from a throwaway contract.

| | size of the thread | a full check | one more vote |
| --- | --- | --- | --- |
| no votes | 0.3 MB | 0.2 s | 0.04 s |
| 4,000 votes, as today | 2.4 MB | 1.8 s | 0.2 s |
| 13,000 votes, as today | 7.2 MB | 4.0 to 5.3 s | not measured |
| 200 ballots of 10 votes | 0.5 MB | 0.4 s | 0.05 s |
| 200 ballots of 499 votes, nearly 100,000 votes | 3.9 MB | 0.7 s | 0.5 s |
| 2,000 ballots of 10 votes | 1.9 MB | 1.6 s | 0.2 s |
| 2,000 ballots of 50 votes | 4.7 MB | 1.8 s | not measured |
| 5,500 ballots of 10 votes | 4.7 MB | 3.9 s | 0.3 s |

A node makes a full check when it gets the thread, and once more at the first change after it has started. So the limit of
today is near 13,000 votes. A ballot costs about as much as two votes, however many votes are in it. The numbers
come from one to four runs, and vary by up to a third.

- **A. One ballot for each member in each thread** (recommended). It lists all votes of the member in that thread,
  under one signature. A new vote replaces the ballot. Then 40 members are 40 signatures, whatever they vote on. 2,000
  ballots could be the limit: they take 1.6 s. The price: if a member
  votes in two tabs at the same moment, only the newer ballot counts. And each
  vote sends the whole ballot again, 40 bytes for each vote in it.
- **B. As today, with a limit** for each member and thread, for example 50 votes, and one for all, such as 4,000.
  Less to build, but in a busy thread the first 80 members use up all votes.

Quotes have the same problem, with about 15,000 in a thread (calculated), and need a limit for all in the same change.

With both, a limit for all needs a rule for who is left out. The date in a vote comes from the voter, who can lie.

## Decision 2: what a vote weighs

**Decided by the user on 28 December 2026: B (one step), if the box below works well enough. It does, see the measurements.** The
weight of a member is the same on the whole board. It comes from how many members like or dislike their posts.

A **reputation box**, one for the whole board, holds one ballot for each member. A line on it is another member, with how
many plus and minus votes the voter has given to all their posts:

```
bob's ballot:   alice   +12  -1
```

- Whoever votes on a post changes two ballots: that of the thread, and their own in this box. So nobody has to collect votes, and
  a browser learns all weights from one box, not from a profile for each voter.
- From each line, only the side with more votes counts, as one member for or against. So a false count gains nothing.
- At most 100 lines on a ballot, and 1,000 ballots. If there are more, those of the members who joined first stay.
- It is a box of its own, so it changes no other address. It comes with ballots and the vote buttons, as the first move of the
  trial board. The real board has it from its first day.
- Open: the formula. A few votes must not count for much yet.

Measured with a throwaway contract on five private nodes with Freenet 1.0.0, all on this computer, mostly one run each. No vote
was lost, and all copies ended up the same:

| ballots of 100 lines | size | a full check | votes on the whole board | until all five nodes show a vote (middle / longest) |
| --- | --- | --- | --- | --- |
| 200 | 0.84 MB | 0.2 s | 5 a minute | 0.45 / 0.7 s |
| 200 | | | 4 a second | 4.9 / 8.3 s |
| 1,000 (full) | 4.2 MB | 0.9 s | 20 a minute | 1.8 / 2.3 s |
| 1,000 (full) | | | 1 a second | 7.7 / 14.3 s |
| 1,000 (full) | | | 4 a second | about 30 / 47 s |

So the box works well enough for the condition above. With a full box, each vote costs every node about 1 s of processor time. A program
reads a full box and works out all weights in less than 0.1 s; a browser was not measured. Also not tested: the real network, a
Raspberry Pi, how much data goes between nodes, a node that was away, and a member who votes in two tabs at once.

To settle when it is built: a member with two certificates from different days, in a box that is exactly full. Two orders of arrival
gave different contents at first, and the same once the copies met.

What was known before the decision:


Clients work this out, so it can change at any time after the launch, with a new webUI.

- **A. Every vote counts 1.** Everybody understands it, and the thread alone is enough to work it out.
- **B. One step** (closest to sofiechan that a browser can do quickly). A vote counts 1 to 3, by how well the voter's own
  posts are rated. For this the profile of each member must also hold the votes about their posts, and the browser
  reads one profile for each voter. Today a profile takes votes about its member, but not about their posts. This part is
  in the contract, so it must be settled before the launch. It could be a ballot too: one from each voter, with all
  their votes about this member's posts.
- **C. All steps.** The weight of the voters of the voters counts too, and so on, as sofiechan seems to do. A browser would
  have to read the whole board.

A small simulation (a throwaway script), with 60 made-up members who mostly judge well and 600 posts. 1.000 means
that every good post is above every bad one:

| | every vote 1 | one step | all steps | all steps, newcomers count 0.1 |
| --- | --- | --- | --- | --- |
| honest members only | 0.996 | 0.995 | 0.994 | 0.975 |
| with 30 bought keys that praise one bad author | 0.974 | 0.973 | 0.972 | 0.952 |
| with 5 members who hide everything good | 0.888 | 0.893 | 0.894 | 0.914 |

- With bought keys, all bad posts of that author reached the top tenth **with every rule**: keys that praise each other
  gain merit. The price of a key and a ban protect against that, not the formula.
- Weights helped only against members who hide good posts, and only a little.
- The members are invented, so this shows what can go wrong, not what will happen.

`docs/what-freechan-is.md` says that votes from people whose posts are well rated should count for more. That is B or C.

Recommended: B is the aim, but launch with A, and store from the first day what B needs. With few members and few votes
B has nothing to work with yet, and it can then come later without a move.

## Decision 3: what the score does

**Decided by the user on 28 December 2026: the buttons look and behave as on sofiechan.** Seen there that day in Chromium,
without a login:

- A tick and a cross, at the right end of the line above a post, and below each entry on the front page. Each has a number of its own
  beside it, and none when nobody has clicked it.
- Grey at first. Under the mouse, the button is filled, green (`#5a9`) or red (`#c65`).
- A click without a login says "log in to judge" beside the buttons, for 4 s, and changes nothing.

What a member sees after a click was only read in the page's code. The pictures of it were tried by giving a post that state
by hand, with nothing sent:

- The symbol and its number stay green or red, and another click takes the vote back. The numbers do not change until the page loads again.
- A small sign turns until the server has the vote, then it says "received" for 1 s.
- The cross also folds the post at once, for the one who clicked it. One line stays, with its first 20 letters, "(view hidden)" and
  the buttons. Opened again, the post has "(collapse hidden)" below it.

Ours differ in this: whole numbers only, "good post" and "junk" as the tooltips, and nobody can vote on their own posts.

**Folding, decided too.** The member's own cross folds the post for them, and it stays folded, because the vote is on their ballot.
For everyone, a post starts folded when its cross number is at least 5 above its tick number. One vote weighs 3 at most, so no
member can do that alone. One click opens it. Only the admin can hide a post completely.

**The front page, decided too.** Under each thread stand its best reply and its newest, in place of the two newest. The browser
reads the numbers from the boxes of the threads that are on the screen, one time and without following them. Until they are
there, the page looks as it does today. Votes do not go to the front page.

Measured on this computer, as WebAssembly in Node.js, which has the same engine as Chromium, with votes in the format of today:

| a thread with | size | from the box to the numbers | 40 such threads |
| --- | --- | --- | --- |
| 25 posts, 200 votes | 134 KB | about 1 ms | 25 to 36 ms |
| 500 posts, 6,000 votes | 3.8 MB | about 28 ms | 1.1 s |

Ballots make the boxes smaller. Not measured: how long the node needs to fetch threads that it does not have.

What was known before the decision:


- Show it as one whole number.
- Under a thread on the front page: the best reply and the newest, as decided in session 5. The front page holds notes and no
  votes, so either the browser reads the 40 threads that it shows, or votes also go to the front page. To be measured.
- Fold a post with a low score, with one click to open it. Never hide it completely: that is for the admin.
- Two buttons whose words say what they are for. sofiechan has "endorse good post" and "hide bad post".

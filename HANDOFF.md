# Handoff

Date: 2026-12-25
Sessions 1 to 3 are done. **Next: session 4, the test audit.**

## What we are doing

Finishing freechan with the user, one topic per session, in the order below. First a
trial board for friends on the real Freenet with throwaway keys (aim: 29 December),
then the launch with the real keys (aim: 1 January).

What freechan is: `docs/what-freechan-is.md`. How we work: `AGENTS.md`.

The survey of 24 December is in `~/freechan-survey.md`, its tests in
`~/freechan-survey-work` (outside this repository; keep them until the fixes are done).
For browser tests, use what the survey left there: Chromium with Playwright, and helpers,
in `browser/` (set `PLAYWRIGHT_BROWSERS_PATH` to its `browsers` folder), and `bin/fdev`.
`cargo make` is installed.

Freenet runs here as a user service that updates itself, connected to the real network on
port 7509: `systemctl --user start freenet.service`, or `stop`. Never test on that node.
Before a round of tests, copy `~/.local/bin/freenet` and `fdev` into the test folder and
use the copies, so that an update cannot change them halfway. Give every test node its own
`--ws-api-port`, or a restart of the service may stop it. `~/.cargo/bin/freenet` is an
older copy that riverjabber's tests use: leave it alone.

What must not be public is in `~/freechan-private-notes.md`; never copy it in here. Its
"session 9", about our VPS, is now sessions 8 and 13.

Hermes is an earlier agent, now paused. The cards (`t_...`) are its notes, in
`~/freechan-survey-work/watch/freenet-watch/kanban.db`. Keep that file until the launch.

The user is here most of the day until 1 January. Use that time to talk and decide.

All 98 tests passed when this history began. Session 3 removed the old tools, scripts and
documents, wrote `docs/design.md`, and started this repository with a new history.

## The archive

The repository we used until 25 December 2026, with its whole history, is the archive. It
stays on the user's server under the name `freechan-old`. It must never become public:
never push to GitHub from a clone of it, and never add it as a remote here. Its files up to
session 2 are on `master` at `bca0192`; the older reports and browser tests are on
`private-records`. To look something up, clone it from the user's server into a folder
outside this repository:

```
git show bca0192:docs/decisions/0031-clearnet-mirror.md
git show origin/private-records:browser-tests/walk.py
git ls-tree -r --name-only origin/private-records
```

Never copy a file from it without checking it against the private notes first.

## How a fix reaches people

The user pictures a contract as a box with two compartments: the rules, and the contents.
Keep using that picture.

- **A bug in the webUI.** The webUI is the contents of its own box. We sign a new one with
  a higher version number, and it replaces the old one. The address stays (tested in the
  survey).
- **A bug in a contract's rules.** The box gets a new address, and the posts must be
  carried across. We still publish only one thing, a new webUI with the new rules inside.
  Members' webUIs make the new boxes and carry the posts. Session 10 builds this.

## Sessions, in order

We rewrite the webUI, the part of freechan that people see in their browser, from scratch
in Rust, with Dioxus. We do it together with the contracts: each session that changes a
contract also builds the part of the webUI that uses it. The old webUI in `web/` gets no
more work, not even fixes.

The webUI is one client among many, so what all clients need goes into shared Rust code.
The webUI, the admin tool, the program that writes the website (13) and a command-line
client (20) all use it.

The numbers changed on 25 December. Older notes may use the old ones.

Before the trial:

4. **Test audit.** Do the tests prove anything? Break the contracts on purpose and see
   which tests notice. All Rust tests passed with the faults of sessions 6 and 7
   present. Includes stronger contract tests (card t_c63c9140). ADR 0033 planned to use
   the merge tests in Freenet's `freenet-scaffold`; freechan does not use that package
   today. See whether they save us tests of our own. Some code is written twice: the
   credential checks (`admission.rs`) and the reading of names, in the thread and profile
   contracts, and the choice between two votes, in `common/` and both contracts. Then
   write browser tests for the new webUI, which see only what a member sees. The survey's
   helpers and the old browser tests on `private-records` may hold useful ideas.
   - More faults to prove with a test first. The review of session 3 confirmed them with
     tests that it did not keep:
     - `validate_full_state` in the thread contract does not check that a credential
       belongs to the author of the post, though single posts are checked. Credentials are
       public, so anyone could make a whole thread with posts signed by a key that nobody
       bought. A computer without a copy of that thread would accept it. Votes in a thread
       have a similar gap: the voter is not compared with the key they are filed under.
     - In the same place, a reply is not compared with the ID it is filed under. So a copy
       can claim to hold a post that does not exist.
     - Two copies of a thread can stay different for good: when a post was hidden twice
       with different reasons, the last to arrive wins, and quotes of one post are kept in
       the order they arrived.
     - Anyone can close any thread, by sending a copy that says it is closed. `merge_states`
       believes it. The admin's signature for closing is not stored, and does not say which
       thread it is for.
   - Prove this one with a test, then fix it: when two copies of a thread merge, one
     refused record refuses the whole copy (`merge_states` in the thread contract). Tested
     for a closed thread; the other cases below are read in the source. Say a copy holds a
     ban, and missed an older reply by that member. It then refuses every copy that has
     the reply, and so gets nobody's newer posts from them either. A closed thread that
     missed a reply does the same, and so can a thread near its limit of 500 posts.
     Skipping the refused reply is not enough: the copies would still differ. First decide
     with the user what happens to a banned member's older replies (see 12). River had a
     fault like it with bans, and fixed it.
5. **The webUI: reading.** Start the new webUI: open a board, its front page and a thread,
   with images. Try it first with the front page alone, inside Freenet's page wrapper, as
   River, Delta and Freenet Mail do it. Measure its size and how fast it opens, then
   decide with the user whether to go on.
   - Start the shared client code first: connect to Freenet, read a board and a thread.
     Try it from the command line, then put the webUI on top. Use the definitions in
     `common/`; the old webUI repeats some of them by hand.
   - Two faults of the old webUI to avoid, each with a test: a click on a link inside
     freechan closes its connection in the wrapper, and the webUI never reconnects.
   - Links name a thread or post by its ID, never by a contract address, so that they
     survive a move. The old webUI does this too (`#/p/...`), but with only the first 8
     characters of the ID, which two posts can share. Decide whether that is enough.
   - Text from posts must never run as code. Test it.
   - Keep the look, which follows sofiechan: `web/src/styles.css`.
   - Write one simple command that sets up a test board, and the part of the key tool that
     it needs. Nothing in this repository can do either today.
   - What the old admin tool had learned about Freenet's node (from its comments, not
     tested): a Rust client must ask for the encoding `native` when it connects; changes to
     one box sent within 100 ms of each other are dropped without a word; and a refused
     change may give no clear answer, so read the box again to be sure.
   - Read the old webUI to learn what it did, but do not copy it. The archive has a list of
     its differences from sofiechan, `docs/reference/sofiechan-ui-parity.md`. Remove `web/`
     when the new webUI does everything it should, after session 11. The archive keeps it.
6. **Names, and logging in.** Remove custom names: today, two claims of one name at the
   same moment split the board for good. Every name comes from the person's key. Make
   the Turko-Mongol and Lovecraftian generator richer (`web/src/v2/anonname.ts`). Decide
   what happens when two keys give the same name: members keep a name for years and
   build a reputation on it, so two of them must never be mistaken for each other. The
   webUI: log in with a key, and show names.
   - See whether the names contract can go altogether: a name worked out from the key
     needs no record. Discuss it with the user. The thread and profile contracts have its
     address in their settings, so today a fix to it moves every thread as well. No
     contract should hold the address of one whose rules may change.
   - `check_vote_claim`, in the thread and user contracts, refuses votes from a key
     without a claimed name. It goes with the names. The rest of the voting waits for 11.
7. **The front page, and posting.** Copies compare a short summary to see whether they
   differ. On the front page it misses a note that is not newer than the thread's last
   activity, and on tag pages it misses every note (both tested). A node that lacks such a
   note never catches up. River leaves this work to `freenet-scaffold`; ours is written by
   hand. Before fixing it by hand, see whether that package fits. The webUI: threads,
   replies, images and tags.
   - The front page and tag pages check signatures on single changes, but not when they
     receive a whole copy (`validate_state` and `merge_peer` in the index contract).
     Anyone could send a false copy that bans members for good, changes the tags (both
     tested) or adds false threads. Write a test that proves it, then fix it here, before
     the trial. The bans and tags are stored without the admin's signature, so what is
     stored has to change too.
   - Notes and quotes carry no credential, only a signature. A new thread brings one
     inside its first post, but the front page and tag pages do not check it. So a key
     that nobody bought can put threads and notes there (read in the source, not tested).
     Nor does the front page check that a new thread's first post belongs to that thread.
   - A thread accepts a title of 256 bytes and 8 tags, but the front page only 128 bytes
     and 5 tags. Such a thread would exist and never be listed. Use one limit for both.
   - The user's idea: could tag pages and profiles be one kind of contract? Both hold the
     same signed notes (`PostNotice`). Profiles take notes only from their own member, and
     also hold votes about that member. Fewer kinds means less to move, but kinds that
     share rules also move together.
8. **An always-on node**, so that the board stays up when the members' computers are off.
   Update Freenet on our VPS, and decide whether it is that node. The node's own ports
   stay closed to the web. Details are in the private notes. The user works on the
   server; agents have no access.
9. **Launch recipe and trial.** Fresh keys, a build that gives the same files in any
   folder, frozen contract files, a safe publishing order (card t_593603f7). Then
   publish the trial, without voting.
   - A built contract holds the path of the home folder where it was built (tested with
     `strings`). It changes the address, and tells the world the name of the user account.
   - This needs the tools for keys and for the admin: tags, bans, hiding, closing. Write
     them on the shared client code. Good habits of the old one: it only showed what it
     would do unless told to send, checked the result afterwards, and refused a key file
     that others could read.
   - Publish the webUI with `fdev website`, which brings its own contract file. Keep our
     own copy and pass it with `--contract-wasm`: if a later `fdev` brings another file,
     our address would change. The file has not changed since it was added on 11 April
     (read in Freenet's Git history). `fdev website init` always prints the address for
     its own file, so take the address from the publish step.

Before the launch:

10. **Moving a board to new contracts** without losing posts (card t_6fa5db9d), as River
    does it. Must be tested before the launch. Read in the source, not tested:
    - `freenet-migrate` has the list of old rules, the search of old addresses, and the
      small signed record described below. Its ready-made carrying step needs contents
      built on `freenet-scaffold`, so what session 7 decides matters here. It also uses a
      newer `freenet-stdlib` than our contracts do; updating theirs changes their addresses.
    - In River, see `common/legacy_room_contracts.toml`, and `generation_watch.rs` and
      `backward_probe.rs` in `ui/src/components/app/freenet_api/`.
    - Every client must do the carrying, so it belongs in the shared code. A member can
      safely carry a box only if its contract checks everything in it. The thread contract
      (session 4), the front page and the tag pages (session 7) do not do so yet.
    - The old way, in the archive, is a script that the admin runs once. It would leave
      behind a reply sent to the old address afterwards. The old notes say it was
      rehearsed once.
    - A tab left open keeps posting to the old address. River's tabs watch a small signed
      record at a fixed address, and reload when it names newer rules. After that, the
      member's webUI looks in the old contract again. Our launch needs the same. Trial
      members can reload by hand the first time.
    - New rules must accept the old contents. What they no longer allow, they must skip,
      not refuse, or the whole thread stays behind.
    - The image contract must never change: posts hold the address of their image, and are
      signed.
11. **Voting**, added to the trial board as our first real move. Search again for
    sofiechan's math, then get as close as we can, and offer the user alternatives.
    Hermes found parts of it but no full formula. The score is worked out by the client,
    in the shared code, so it can change later. What a vote records is in the contract and
    is hard to change, so settle it before the launch: today the voter, the target, for or
    against, and a time that the voter's own computer supplies. Every key can vote. The
    webUI: the vote buttons and the score.
12. **Keys and moderation, made simple.** Keys made in the member's browser and stamped
    blind, as Ghost Keys does (read in its README), but with our own stamp. This changes
    the key format, so settle the format before the launch even if the shop comes later.
    The issuer key cannot be withdrawn today: its certificate is in the settings of every
    box, so a stolen one could stamp keys until the board moves to new addresses.
    Losing a key loses years of reputation, so keeping a safe copy must be easy. Bans:
    the contracts accept votes from a banned key, and its posts in any thread where it
    was not banned separately. The front page refuses its new threads and notes, but the
    tag pages and profiles do not (read in the source). This is a
    contract fault, so fix it before the launch.
13. **The read-only website**, for readers without Freenet. A small program writes each
    thread as plain HTML and CSS, without JavaScript, so it also works in Tor Browser at
    its strictest setting. It runs on our VPS; see session 8.
14. **New posts appear by themselves**, without reopening the webUI. This is on by default,
    and a button turns it off and on.
15. **A freechan delegate for SkeletonKeys**, to stay logged in after a reload and keep
    posts that were not sent yet. Delegates do not need Freenet's Ghost Keys (read in
    the source; prove it on a local node first).
16. **Faster posting.** On the old webUI, a thread with an image took 7 s on a fast
    connection and 11 s on a slow one. Show the user's own post at once, show the
    progress of an upload, and make the sending itself faster. Retry when a node is busy
    (card t_1eb52c98).
17. **Flood protection** (card t_cf68f8af), without Ghost Keys.
18. **Launch.** Final build, real keys, publish. This is a new board: it gets new
    addresses, the webUI's too, and trial posts do not come along.

After the launch:

19. **Selling keys for Monero.** The user's shop, a program of its own, checks a payment
    and hands out a key made in advance. It records which key went to which payment.
    Replace that with the keys of session 12. The user's idea, in the style of
    `freenet-bitcoin`: a separate address whose private view key is public, so anyone can
    check what came in, and nobody can spend it. ADR 0040 rejects a port for three
    reasons. This idea answers one (only the owner holds the view key) and worsens another
    (a permanent public record of income). The ADR also describes proof by the buyer's
    transaction key, which needs no view key. Compare the two. Open: how a payment is
    matched to its buyer, and what a public view key gives away for good.
20. **A client for Emacs.** The user wants to write `freechan.el`, to read, post and vote
    from Emacs. Give it a small command-line program, built on the shared client code,
    that prints JSON, as `riverctl` does for River. Emacs then needs no cryptography or
    Freenet protocol of its own. ADR 0007 is an earlier idea for reading in Emacs.

If time runs out, 15, 16 and 17 can follow the launch, but only once 10 works.

## Decided by the user

In session 3:

- The old tools were written by a weaker AI. Throw them away and write what we need from
  scratch.
- The layout: main folders stay, new tools go in `tools/`, and `web/` stays until the new
  webUI replaces it.
- The logo with the three rings may be public.
- The licence is the GPL, version 3. The user has no strong preference between free
  licences.

In session 2:

- Voting comes after the trial, and is our first real move.
- The website comes after the trial. Members of the trial need Freenet anyway.
- We carry posts across the way River does.
- Keeping the admin's own keys safe is the admin's concern. freechan does not deal with
  their loss or theft.
- Use existing tools where they fit, such as Freenet's own website contract.

In session 1:

- Anyone who pays gets a key, without an invitation. A price of about 5 dollars keeps most
  disruptors out. The user can stop issuing keys or raise the price.
- For the trial, the user hands keys to friends.
- Every key can vote.
- The website is read-only, in plain HTML and CSS, without JavaScript.
- The webUI is rewritten from scratch in Dioxus, along with the work on the contracts.
  The old webUI is not carried along. Where JavaScript cannot be avoided, use
  TypeScript.
- The webUI is one client among many. The user plans one for Emacs.
- A ban must be a proper ban: the contracts refuse both posts and votes from a banned key,
  everywhere on the board (session 12).
- 29 December is an aim, not a deadline. Do the work well, and see when it is ready.
- Voting should come as close to sofiechan's as we can get. Alternatives are welcome.
- How keys are made was left to the agent, for now. The choice: in the member's browser,
  stamped blind.

Before that:

- The faults in sessions 5, 6, 7 and 9 get fixed, one at a time.
- No custom names.
- The admin of a board controls who gets an identity. No dependence on Ghost Keys,
  which only Freenet issues.
- The public repository starts with a new history. The old one stays on the user's server.
- GitHub becomes the public repository; the user pushes there. This clone keeps only
  the user's own server as its remote.
- The user alone holds the keys and moderates. The real keys stay offline, and no
  agent sees them.
- The smaller problems are acceptable for the trial, but not for the launch.
- Publishing to the real Freenet is agreed in principle once the fixes pass their tests.
  The user must still be there and say yes.

## Questions for the user

- Session 6: can the names contract go altogether?
- Session 4 or 12: when a member is banned, what happens to their older replies that some
  copies of a thread have not seen yet?
- Session 12: between the launch and session 19, does the old shop sell keys, or do you
  hand them out?

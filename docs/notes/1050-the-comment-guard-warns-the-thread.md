# §1050. The comment guard warns the thread (2026-12-24)

*2026-12-24*

GitHub emails a comment to everyone watching as soon as it is posted,
and hiding it (`docs/notes/976-the-comment-guard.md`) does not recall
that, even in the nine seconds it took on #948. A comment on the
thread goes out the same way, so after the guard hides one it posts a
warning there: what happened, not to follow it, and what to do if you
already did. Agreed on #766.

The text is `scripts/comment-guard-warning.md`, posted as it stands, so
rewording it touches no code. It does not quote the lure or name the
account.

- **Only after a real hide.** The step runs when the hide has succeeded,
  so never in a dry run, never for a match that is only labeled or
  logged, and not for a review or a review comment on a pull request
  from a fork, where the token cannot hide. If labeling the thread fails, the warning still goes out.
- **Once a day a thread.** The warning carries an HTML comment as its
  mark, and none is posted if the thread's last hundred comments hold a
  marked one under a day old. The mark counts only from Actions' own
  account: a lure could carry it otherwise, and go unwarned.
- **On the thread, not as a reply.** In a discussion it is a comment of
  its own, through that kind's own mutation.
- **It sets nothing off.** GitHub starts no workflow for a comment made
  with a workflow's token, and the self-test holds the text to the
  guard's own rules.

Two lures hidden on one thread in the same few seconds can each post a
warning, since neither run sees the other's. A concurrency group would
stop that, but GitHub cancels a waiting run when another joins the
group, and that would leave a lure unread. A second warning is the
cheaper mistake.

The warning is as late as the hide when the run waits for a runner
(#953).

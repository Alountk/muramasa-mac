# 006 Review process

## Symptom
PR #85 was merged before its six CodeRabbit comments were read; #86 had to fix them.

## Cause
The merge was gated on the check turning green, and the monitor's "comments on this head" line can be empty while
comments exist (the review also puts findings in its body, and re-posts fixed findings anchored to later heads).

## Fix
Before every merge: read the inline comments, the review bodies (`gh pr view N --json reviews`) and each comment's
`original_commit_id`; fix valid findings, answer re-posted ones once, then merge.

## Lesson
A green check is not a review. Read the findings, not the verdict.

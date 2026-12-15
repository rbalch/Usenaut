---
id: H-1214-a-stub-red-hides-a-wrong-acceptance-assertion
kind: harness
title: 'A stub red hides a wrong acceptance assertion'
date: '2026-12-14'
bin: null
---
### H-1214-a-stub-red-hides-a-wrong-acceptance-assertion — A stub red hides a wrong acceptance assertion
- **Date:** 2026-12-14 (TL-02)
- **Claim:** an acceptance test asserts something false about its fixture, and the `todo!()` stub makes it fail before that assertion is ever reached, so the red proof passes and the error surfaces only once the code exists, as an edit after the red commit.
- **Action:** soft — noted. The reviewer judged both edits corrections of a wrong reading, not tests fitted to code. A builder step that runs each acceptance test's fixture facts against the fixture before committing the red would catch it.
- **Notes:** TL-02 asserted a tie in the dropped-reason counts that the dune fixture does not have (41/10/6/1), and a panel row one off. Related to H-1210-fixture-changed-after-the-red-commit-went-unreported and H-1211-existing-assertions-edited-after-the-red-commit, but the mechanism differs: the stub's panic, not a fixture change, hid it. Not H-1212-a-task-states-a-tool-or-format-fact-nobody-ran or H-1213-a-criterion-s-example-breaks-its-own-precondition: TL-02's task stated no tie; the wrong fact came from the builder's own test.

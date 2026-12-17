---
id: H-1216-a-tool-runs-a-test-change-in-the-wrong-checkout
kind: harness
title: 'A tool runs a test change in the wrong checkout'
date: '2026-12-16'
bin: null
---
### H-1216-a-tool-runs-a-test-change-in-the-wrong-checkout
- **Claim**. A tool can switch directories after the shell enters a disposable checkout. The first deliberate test break ran in the feature checkout during verification.
- **Action**. The builder restored the files byte for byte and repeated the check in the disposable checkout. The clean feature checkout passed the full gate again. Check the working directory from inside the command before a deliberate change.

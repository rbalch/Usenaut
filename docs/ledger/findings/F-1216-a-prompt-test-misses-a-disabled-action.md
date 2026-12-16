---
id: F-1216-a-prompt-test-misses-a-disabled-action
kind: finding
title: 'A prompt test misses a disabled action'
date: '2026-12-16'
bin: '2'
---
### F-1216-a-prompt-test-misses-a-disabled-action
- **Claim**. An unavailable action may stay in model instructions even when the menu lacks it.
- **Risk**. L2 × I2. This requires a prompt edit that diverges from the menu. The model may spend a step on an invalid answer.
- **Evidence**. Adding an instruction to ask in the unattended path passed 229 tests.
- **Action**. Check the system and user prompts and allowed IDs with the same no-input fake. Break each path deliberately.

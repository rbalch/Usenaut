---
id: F-1216-a-repeated-key-approves-two-steps
kind: finding
title: 'A repeated key approves two steps'
date: '2026-12-16'
bin: '2'
---
### F-1216-a-repeated-key-approves-two-steps
- **Claim**. Using Return for two successive actions can let keyboard repeat confirm a download. A terminal may send the same bytes for a repeat and a new press.
- **Risk**. L2 × I4. A user must hold Return into the next screen. A second byte can start downloads without the intended confirmation.
- **Evidence**. With one episode missing, a second Return after 550 ms saved a fixture file. Clearing queued keys did not help when the repeat arrived later.
- **Action**. Use Enter to choose the floor and Y for final approval as the user requested. Check a delayed Return, a queued Y and a fresh Y.

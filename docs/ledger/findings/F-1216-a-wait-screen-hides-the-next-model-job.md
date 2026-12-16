---
id: F-1216-a-wait-screen-hides-the-next-model-job
kind: finding
title: 'A wait screen hides the next model job'
date: '2026-12-16'
bin: '2'
---
### F-1216-a-wait-screen-hides-the-next-model-job
- **Claim**. The screen can stay open to guard input but stop drawing progress as soon as a search ends.
- **Risk**. L3 × I2. Close results can trigger ranking after search. The user sees a stopped timer during a real wait.
- **Evidence**. Two captures two seconds apart showed the search job at zero seconds while the fixture served a five-second ranking call.
- **Action**. Check both the next label and advancing timer during a delayed second job. Keep the guard against early picks.

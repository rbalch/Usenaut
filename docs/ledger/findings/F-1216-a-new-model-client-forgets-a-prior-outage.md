---
id: F-1216-a-new-model-client-forgets-a-prior-outage
kind: finding
title: 'A new model client forgets a prior outage'
date: '2026-12-16'
bin: '2'
---
### F-1216-a-new-model-client-forgets-a-prior-outage
- **Claim**. Opening a season inside one request can reset the state that stops model retries.
- **Risk**. L3 × I2. During an outage, opening a below-bar season adds another wait and warning.
- **Evidence**. The fixture logged a failed parse call followed by a second failed call when season nine opened.
- **Action**. Keep the request client across screens and assert the total call count after navigation.

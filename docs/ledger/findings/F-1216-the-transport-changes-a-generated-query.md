---
id: F-1216-the-transport-changes-a-generated-query
kind: finding
title: 'The transport changes a generated query'
date: '2026-12-16'
bin: '2'
---
### F-1216-the-transport-changes-a-generated-query
- **Claim**. The search text in a menu can differ from the query the provider gets.
- **Risk**. L5 × I2. Every dotted episode query became a duplicate of the earlier spaced query, wasting a step.
- **Evidence**. The loopback service received spaces for both requests. A separate dotted route returned two samples after the fix.
- **Action**. Verify both forms on the wire. Preserve validated generated dots on retries while keeping the existing rules for user text.

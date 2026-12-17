---
id: H-1216-a-terminal-probe-assumes-a-read-starts-at-a-frame-boundary
kind: harness
title: 'A terminal probe assumes a read starts at a frame boundary'
date: '2026-12-16'
bin: null
---
### H-1216-a-terminal-probe-assumes-a-read-starts-at-a-frame-boundary
- **Claim**. A PTY read can split the clear sequence from the frame. The wide stderr check failed even though the full stream contained both in order.
- **Action**. Check each frame and the final clear in the joined stream.

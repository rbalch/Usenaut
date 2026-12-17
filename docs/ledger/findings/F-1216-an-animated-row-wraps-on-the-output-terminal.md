---
id: F-1216-an-animated-row-wraps-on-the-output-terminal
kind: finding
title: 'An animated row wraps on the output terminal'
date: '2026-12-16'
bin: '2'
---
### F-1216-an-animated-row-wraps-on-the-output-terminal
- **Claim**. A waiting frame must fit inside the width of the descriptor that displays it. Use different terminal widths for stderr and the controlling terminal and check that no frame wraps.
- **Action**. Read the current stderr width in main. Reserve the final cell and shorten the label as needed.

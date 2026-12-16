---
id: F-1216-an-unreadable-option-still-accepts-a-key
kind: finding
title: 'An unreadable option still accepts a key'
date: '2026-12-16'
bin: '2'
---
### F-1216-an-unreadable-option-still-accepts-a-key
- **Claim**. Checking the number of visible rows alone can enable a choice whose label the screen has clipped.
- **Risk**. L2 × I2. This needs a small pane. A user can choose the wrong title and have to rerun the command.
- **Evidence**. A four-column pane showed just three digits and accepted Stop. A seven-column pane showed ellipses and let the user open the show.
- **Action**. Use the same layout calculation for input and drawing. Require readable options or show a resize notice. Keep Escape available.

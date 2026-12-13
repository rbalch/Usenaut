---
id: P-1211-parsers-of-outside-data-get-varied-examples
title: 'Parsers of outside data get varied examples.'
date: '2026-12-11'
---
- **P-1211-parsers-of-outside-data-get-varied-examples: Parsers of outside data get varied examples.**
  A task whose code parses data from an outside service (an NZB, an API response) is tested on
  more than one shape of input, not only the one capture at hand. When the captures are all one
  shape, add a couple of hand-built examples of other shapes the format allows (an NZB listing a
  RAR-split set, odd subject lines, several groups), marked as hand-built (a comment at the top,
  a `synthetic-` name), rather than wait for or spend on more live captures. Text formats only:
  a file only a tool can make (an archive) follows
  P-1211-fixtures-from-unfree-tools-are-made-once-and-committed. At the HTF-05 task-critic stop (2026-12-11) the human answered "rule of 3 add 2
  more?", then: "you only have one example work against. maybe add another 2 random examples. i
  felt like it was too specific to the one example you had", and chose hand-built over capturing
  two more real NZBs with their key.

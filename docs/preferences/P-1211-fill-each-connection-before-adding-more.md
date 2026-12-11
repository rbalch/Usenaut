---
id: P-1211-fill-each-connection-before-adding-more
title: 'Fill each connection before adding more.'
date: '2026-12-11'
---
- **P-1211-fill-each-connection-before-adding-more: Fill each connection before adding more.**
  Download speed matters ("speed is important when downloading files of these size", "do
  whatever to make it as fast as possible per pipe", 2026-12-11), but not by opening many
  connections ("i don't want to go nuts on concurrent connections", and wants each connection used
  fully). Fix what idles a connection (disk waits on the network thread, a
  redirect per request, small requests) before raising `segments` or `concurrent_files`, and
  measure between steps. Inferred, not asked (G-21, #75): a little more refetch on resume is an
  acceptable price for speed; ask before trading more resume cost than one chunk per connection.

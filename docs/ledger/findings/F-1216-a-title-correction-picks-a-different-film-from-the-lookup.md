---
id: F-1216-a-title-correction-picks-a-different-film-from-the-lookup
kind: finding
title: 'A title correction picks a different film from the lookup'
date: '2026-12-16'
bin: '2'
---
### F-1216-a-title-correction-picks-a-different-film-from-the-lookup
- **Claim**. The film a correction adopts should match the ID whose details TMDB fetched. Feed both paths a higher unreleased result and a later released exact match and check ID, year, runtime and query count.
- **Risk**. L2 × I3. A correction needs two matching films in this order. Adopting the wrong year steers the file search toward a different movie. The user can enter the correct title directly.
- **Evidence**. A fake returned a 2099 film before the released 2024 Dune film. The correction picked 2099 while the detail lookup chose 2024.
- **Action**. Share the ranked hit selection across these paths.

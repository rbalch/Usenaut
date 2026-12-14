---
id: H-1213-a-try-it-s-demo-data-cannot-show-the-behaviour
kind: harness
title: "A Try it's demo data cannot show the behaviour"
date: '2026-12-13'
bin: null
---
### H-1213-a-try-it-s-demo-data-cannot-show-the-behaviour — A Try it's demo data cannot show the behaviour
- **Date:** 2026-12-13 (TP-09)
- **What happened:** TP-09's Try it picked the fixture's 720p avi three times to show a resolution pattern, but learning reads release names and that file's name carries neither resolution nor codec, so no pattern could form. The task even noted "no codec in its name". The plan-time and dispatch-time critics both read the fixture's table, not the release names. The builder found it; the orchestrator rewrote the Try it to use the codec dimension.
- **Lesson:** when a Try it depends on a property of fixture data, the critic should check that property in the data the code actually reads (here the release name), not in a derived column.

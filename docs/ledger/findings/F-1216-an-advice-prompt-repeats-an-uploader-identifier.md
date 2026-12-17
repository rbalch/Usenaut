---
id: F-1216-an-advice-prompt-repeats-an-uploader-identifier
kind: finding
title: 'An advice prompt repeats an uploader identifier'
date: '2026-12-16'
bin: '2'
---
### F-1216-an-advice-prompt-repeats-an-uploader-identifier
- **Claim**. A model request that omits the uploader field can still include its value in other fields. Inspect the full request using a compound poster whose address also appears in a sample filename, and a poster whose name also supplies the release group.
- **Risk**. L2 × I2. The formats occur in supported input, but the tests do not show how often the fields overlap. The configured local model receives a third party's identifier. The brief explicitly excludes it.
- **Evidence**. Both reviewers reproduced the sample case with fakes. The release group also kept the uploader after the sample replaced it.
- **Action**. Check every outbound plan field with fake model tests. Keep ordinary release information useful.

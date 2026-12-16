---
id: H-1216-a-cli-test-inherits-user-settings-for-a-valid-request
kind: harness
title: 'A CLI test inherits user settings for a valid request'
date: '2026-12-16'
bin: null
---
### H-1216-a-cli-test-inherits-user-settings-for-a-valid-request
- **Claim**. A binary usage test inherited user settings. Once the CLI accepted bare text, the old invalid command became a valid request. The first gate got exit 1 after 17 seconds. Captured output cannot establish whether any service received a call.
- **Action**. Test missing text with no arguments. Clear the child environment and give it temporary home, config and data paths.

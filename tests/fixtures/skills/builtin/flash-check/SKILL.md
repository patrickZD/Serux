---
name: flash-check
description: Check flash health on an embedded Linux board before a firmware update.
license: MIT
metadata:
  version: "1.0.0"
---
# Flash check

1. Run `df -h` and `cat /proc/mtd` and read the sizes.
2. For partition layout details read `references/commands.md`.

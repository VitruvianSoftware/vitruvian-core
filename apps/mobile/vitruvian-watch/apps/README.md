# Apps

## Overview
Subsystem blueprint grouping child modules under `apps/mobile/vitruvian-watch/apps`.

## Subdirectories & Boundaries
- [common](./common/README.md): Subsystem blueprint grouping child modules under apps/mobile/vitruvian-watch/apps/common.
- [home-control](./home-control/README.md): Subsystem blueprint grouping child modules under apps/mobile/vitruvian-watch/apps/home-control.
- [code](./code/README.md): Subsystem blueprint grouping child modules under apps/mobile/vitruvian-watch/apps/code.
- [remote](./remote/README.md): Subsystem blueprint grouping child modules under apps/mobile/vitruvian-watch/apps/remote.
- [scripts](./scripts/README.md): Subsystem blueprint grouping child modules under apps/mobile/vitruvian-watch/apps/scripts.
- [vitruvian-pulse](./vitruvian-pulse/README.md): Subsystem blueprint grouping child modules under apps/mobile/vitruvian-watch/apps/vitruvian-pulse.


## Launch tests
Each app has a `:launch_test` (the shared `//packages/android-launch-test`) that installs it
on a Wear OS emulator or watch, launches `MainActivity`, and fails on a crash. They are
`manual`; CI runs all four in the `vitruvian-watch-launch` unit on a Wear OS 7.1 emulator.
To run one locally, boot a Wear OS emulator and pass the environment through:

```sh
bazel test //apps/mobile/vitruvian-watch/apps/code:launch_test \
  --test_env=ANDROID_HOME --test_env=ANDROID_SERIAL --test_env=PATH --test_output=all
```

# log-cap

## What it gives you

A zero-dependency standard-library Rust library (`vitruvian_log_cap`) that caps
unbounded LaunchAgent and daemon log files (`StandardOutPath` /
`StandardErrorPath`) without breaking open file descriptors:

- `DEFAULT_MAX_BYTES` — default `2 MiB` (`2 * 1024 * 1024` bytes) cap per log file.
- `cap_fd(fd, path, max_bytes)` — verifies that open file descriptor `fd` resolves
  to the same device/inode as `path` and carries `O_APPEND`; once larger than
  `max_bytes`, copies the current file to `<path>.1` and truncates `fd` to `0`.
- `cap_stdio_logs(stdout_path, stderr_path, max_bytes)` — caps standard output (`1`)
  and standard error (`2`) log files safely (including when both descriptors point
  to the same file).

## When to use it

Use `//packages/log-cap:vitruvian_log_cap` in any Rust daemon or LaunchAgent
that logs via `launchd` `StandardOutPath` / `StandardErrorPath` or `O_APPEND`
file descriptors and needs bounded disk growth (`<= 2 MiB` active + `1` `.1` backup).

## When not to use it

Do not call `cap_fd` on descriptors opened without `O_APPEND`; truncating a
non-append descriptor whose write offset is past `0` leaves NUL sparse holes on
the next write (`cap_fd` refuses to rotate unless `O_APPEND` is set).
